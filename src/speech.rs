//! Speaking instead of typing, where the system can turn speech into text: on Windows. Linux has
//! no such service, so there the microphone buttons are not shown.

use crate::model::Tx;

pub const AVAILABLE: bool = cfg!(windows);

/// Listen for one sentence; `AppEvent::Heard` has it.
#[cfg(windows)]
pub fn listen(tx: Tx) {
    use windows::Media::SpeechRecognition::{SpeechRecognitionResultStatus, SpeechRecognizer};
    let hear = || -> windows::core::Result<Option<String>> {
        let r = SpeechRecognizer::new()?;
        r.CompileConstraintsAsync()?.join()?;
        let heard = r.RecognizeAsync()?.join()?;
        let good = heard.Status()? == SpeechRecognitionResultStatus::Success;
        Ok(good.then(|| heard.Text().map(|t| t.to_string_lossy())).transpose()?)
    };
    let _ = std::thread::Builder::new().name("speech".into()).spawn(move || {
        // (most often refused because speech recognition is off in the system's privacy settings)
        let heard = hear().map(Option::unwrap_or_default).map_err(|e| {
            eprintln!("creative-island: speech: {e}");
            crate::i18n::t("speech.off").to_string()
        });
        let _ = tx.send_event(crate::model::AppEvent::Heard(heard));
    });
}

#[cfg(unix)]
pub fn listen(_tx: Tx) {}
