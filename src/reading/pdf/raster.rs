use super::Document;
use nsh_core::{element::ImageSrc, prelude::*};
use reader_runtime::formats::render_pdf_page;
use std::sync::{Arc, mpsc};

pub struct Pages {
    jobs: mpsc::Sender<Job>,
    pub error: Signal<String>,
}

struct Job {
    index: usize,
    scale: f32,
    reply: async_channel::Sender<Option<ImageSrc>>,
}

impl Pages {
    pub fn new(document: Arc<Document>) -> Self {
        let (jobs, queue) = mpsc::channel::<Job>();
        std::thread::spawn(move || {
            for job in queue {
                if job.reply.is_closed() {
                    continue;
                }
                let page = &document.pages()[job.index];
                let (w, h) = page.render_dimensions();
                let scale = job.scale.min(4096. / w.max(h));
                let image = render_pdf_page(page, scale)
                    .map(|img| ImageSrc::rgba(img.width(), img.height(), img.into_raw()));
                let _ = job.reply.try_send(image);
            }
        });
        Self {
            jobs,
            error: signal(String::new()),
        }
    }

    pub fn image(&self, index: usize, scale: f32) -> Signal<ImageSrc> {
        let image = signal(ImageSrc::from(""));
        let error = self.error;
        let (reply, receiver) = async_channel::bounded(1);
        let _ = self.jobs.send(Job {
            index,
            scale,
            reply,
        });
        spawn(async move {
            match receiver.recv().await {
                Ok(Some(src)) => image.set(src),
                Ok(None) => error.set(format!("第 {} 页渲染失败", index + 1)),
                Err(_) => {}
            }
        });
        image
    }
}
