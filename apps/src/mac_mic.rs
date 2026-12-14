//! Ask only on a capture gesture. A permission reply must never start a stale take.
use anyhow::{Context, Result};
use block2::RcBlock;
use objc2_av_foundation::{AVAuthorizationStatus as Status, AVCaptureDevice, AVMediaTypeAudio};

pub(super) enum Access {
    Granted,
    Pending,
    Denied,
    Restricted,
}

pub(super) fn check(reply: impl Fn(bool) + Send + Sync + 'static) -> Result<Access> {
    // SAFETY: AVFoundation accepts its audio constant for both calls. The
    // framework copies the escaping block and can invoke it on a worker queue.
    let audio = unsafe { AVMediaTypeAudio }.context("Microphone access unavailable")?;
    Ok(
        match unsafe { AVCaptureDevice::authorizationStatusForMediaType(audio) } {
            Status::Authorized => Access::Granted,
            Status::Denied => Access::Denied,
            Status::NotDetermined => {
                let callback = RcBlock::new(move |allowed| reply(bool::from(allowed)));
                unsafe {
                    AVCaptureDevice::requestAccessForMediaType_completionHandler(audio, &callback);
                }
                Access::Pending
            }
            _ => Access::Restricted,
        },
    )
}
