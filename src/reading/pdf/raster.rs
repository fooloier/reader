use super::Document;
use hayro::vello_cpu::peniko::ImageAlphaType::AlphaPremultiplied;
use nsh_core::element::ImageSrc;
use nsh_core::prelude::*;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};

pub struct Pages {
    jobs: mpsc::Sender<Job>,
    owner: Owner,
    active: Vec<Option<Arc<AtomicBool>>>,
    pub images: Vec<Signal<ImageSrc>>,
    pub error: Signal<String>,
    scale: f32,
    range: std::ops::Range<usize>,
}

struct Job {
    index: usize,
    scale: f32,
    active: Arc<AtomicBool>,
    reply: async_channel::Sender<Result<ImageSrc, String>>,
}

impl Pages {
    pub fn new(document: Arc<Document>) -> Self {
        let count = document.pages().len();
        let (jobs, queue) = mpsc::channel::<Job>();
        std::thread::spawn(move || {
            for job in queue {
                if !job.active.load(Ordering::Relaxed) {
                    continue;
                }
                let result = render(&document, job.index, job.scale);
                let _ = job.reply.try_send(result);
            }
        });
        Self {
            jobs,
            owner: Owner::current(),
            active: vec![None; count],
            scale: 0.,
            range: 0..0,
            images: (0..count).map(|_| signal(ImageSrc::from(""))).collect(),
            error: signal(String::new()),
        }
    }

    pub fn show(&mut self, range: std::ops::Range<usize>, scale: f32) {
        if self.scale == scale && self.range == range {
            return;
        }
        for i in self.range.clone() {
            if self.scale != scale || !range.contains(&i) {
                if let Some(flag) = self.active[i].take() {
                    flag.store(false, Ordering::Relaxed);
                }
                self.images[i].set(ImageSrc::from(""));
            }
        }
        self.scale = scale;
        self.range = range.clone();
        for i in range {
            if self.active[i].is_some() {
                continue;
            }
            let active = Arc::new(AtomicBool::new(true));
            self.active[i] = Some(active.clone());
            let (reply, receiver) = async_channel::bounded(1);
            let _ = self.jobs.send(Job {
                index: i,
                scale,
                active: active.clone(),
                reply,
            });
            let image = self.images[i];
            let error = self.error;
            self.owner.run(|| {
                spawn(async move {
                    if let Ok(result) = receiver.recv().await
                        && active.load(Ordering::Relaxed)
                    {
                        match result {
                            Ok(src) => image.set(src),
                            Err(message) => error.set(message),
                        }
                    }
                })
            });
        }
    }
}

impl Drop for Pages {
    fn drop(&mut self) {
        for active in self.active.iter().flatten() {
            active.store(false, Ordering::Relaxed);
        }
    }
}

fn render(doc: &Document, index: usize, scale: f32) -> Result<ImageSrc, String> {
    let (w, h) = doc.pages()[index].render_dimensions();
    let scale = scale.min(4096. / w.max(h));
    let pix = hayro::render_pdf(
        doc,
        scale,
        Default::default(),
        &Default::default(),
        Some(index..=index),
    )
    .and_then(|mut pages| pages.pop())
    .ok_or_else(|| format!("第 {} 页渲染失败", index + 1))?;
    let (w, h) = (pix.width().into(), pix.height().into());
    let mut pixels = pix.take_rgba8(AlphaPremultiplied);
    for pixel in pixels.as_chunks_mut::<4>().0 {
        let white = 255 - pixel[3];
        for c in &mut pixel[..3] {
            *c = c.saturating_add(white);
        }
        pixel[3] = 255;
    }
    Ok(ImageSrc::rgba(w, h, pixels))
}
