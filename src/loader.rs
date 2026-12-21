//! 后台图片加载器：在工作线程里解码整张图片，UI 线程只负责取结果并上传纹理。
//!
//! 每次请求都会整体替换等待队列，所以连续快速切换时，过时的请求会被直接丢弃，
//! 不会白白占用解码线程。

use std::collections::{HashSet, VecDeque};
use std::panic::{self, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;

use eframe::egui::Context;

use crate::decode::{LoadedImage, load_full_image};
use crate::thumb_cache::SourceStamp;

pub struct LoadResult {
    pub path: PathBuf,
    /// 解码开始前记录的源文件指纹，用来在之后判断缓存的图片是否已被外部修改。
    pub stamp: Option<SourceStamp>,
    pub image: Result<LoadedImage, String>,
}

#[derive(Default)]
struct State {
    generation: u64,
    queue: VecDeque<PathBuf>,
    running: HashSet<PathBuf>,
}

type Shared = Arc<(Mutex<State>, Condvar)>;

struct Message {
    generation: u64,
    result: LoadResult,
}

pub struct ImageLoader {
    shared: Shared,
    rx: Receiver<Message>,
}

impl ImageLoader {
    pub fn new(ctx: &Context, threads: usize) -> Self {
        let shared: Shared = Arc::new((Mutex::new(State::default()), Condvar::new()));
        let (tx, rx) = mpsc::channel();

        for index in 0..threads.max(1) {
            let shared = Arc::clone(&shared);
            let tx = tx.clone();
            let ctx = ctx.clone();
            let _ = thread::Builder::new()
                .name(format!("picviewer-loader-{index}"))
                .spawn(move || worker(shared, tx, ctx));
        }

        Self { shared, rx }
    }

    /// 丢弃所有进行中和排队中的请求（例如切换了文件夹）。
    pub fn reset(&mut self) {
        let mut state = lock(&self.shared.0);
        state.generation += 1;
        state.queue.clear();
        state.running.clear();
    }

    /// 用 `paths`（按优先级从高到低）替换等待队列。正在解码的路径不会重复排队。
    pub fn request(&mut self, paths: impl IntoIterator<Item = PathBuf>) {
        let mut state = lock(&self.shared.0);
        state.queue.clear();
        for path in paths {
            if !state.running.contains(&path) {
                state.queue.push_back(path);
            }
        }
        drop(state);
        self.shared.1.notify_all();
    }

    /// 取走所有已完成、且属于当前这一代的结果。
    pub fn poll(&mut self) -> Vec<LoadResult> {
        let generation = lock(&self.shared.0).generation;
        let mut results = Vec::new();
        while let Ok(message) = self.rx.try_recv() {
            if message.generation == generation {
                results.push(message.result);
            }
        }
        results
    }
}

fn worker(shared: Shared, tx: mpsc::Sender<Message>, ctx: Context) {
    loop {
        let (generation, path) = {
            let mut state = lock(&shared.0);
            loop {
                if let Some(path) = state.queue.pop_front() {
                    state.running.insert(path.clone());
                    break (state.generation, path);
                }
                state = shared.1.wait(state).unwrap_or_else(|err| err.into_inner());
            }
        };

        let stamp = SourceStamp::of(&path);
        let image = panic::catch_unwind(AssertUnwindSafe(|| load_full_image(&path)))
            .unwrap_or_else(|_| Err(crate::tr!("无法解码图片: {err}", err = "internal error")));

        let sent = tx.send(Message {
            generation,
            result: LoadResult {
                path: path.clone(),
                stamp,
                image,
            },
        });
        lock(&shared.0).running.remove(&path);
        if sent.is_err() {
            return;
        }
        ctx.request_repaint();
    }
}

fn lock(mutex: &Mutex<State>) -> MutexGuard<'_, State> {
    mutex.lock().unwrap_or_else(|err| err.into_inner())
}
