//! Experimental policy classification. These values are not file-release capabilities.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PolicyObservation {
    Enable,
    PromptRequired,
    DeniedOrUnknown,
}

pub fn classify_policy_hresult(hr: i32) -> PolicyObservation {
    match hr {
        0 => PolicyObservation::Enable,         // S_OK
        1 => PolicyObservation::PromptRequired, // S_FALSE, never implicit consent
        _ => PolicyObservation::DeniedOrUnknown,
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SavePromptObservation {
    SaveSelected,
    Cancelled,
    DeniedOrUnknown,
}

pub fn classify_save_prompt(hr: i32, action: i32) -> SavePromptObservation {
    match (hr, action) {
        (0, 1) => SavePromptObservation::SaveSelected,
        (0, 0) => SavePromptObservation::Cancelled,
        _ => SavePromptObservation::DeniedOrUnknown,
    }
}

/// Compile-only adapter for a future, explicitly approved interactive native UI.
/// No current entrypoint invokes this; no automation selects an OS security prompt.
#[cfg(windows)]
pub mod interactive_candidate {
    use super::{
        classify_policy_hresult, classify_save_prompt, PolicyObservation, SavePromptObservation,
    };
    use windows::core::Interface;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Shell::{
        IAttachmentExecute, ATTACHMENT_ACTION_CANCEL, ATTACHMENT_PROMPT_SAVE,
    };

    /// # Safety
    /// Caller must be on the COM STA owning the real native, visible, verified HWND,
    /// have bound the exact attachment source/name/path and validated user provenance,
    /// hold no mutex or mutable application resources through the modal loop, and
    /// independently check lifetime, timeout, cancellation and artifact identity
    /// after this call. This is a candidate adapter only; the OS prompt's observed
    /// Save selection is not evidence that Save succeeded, or that a file is safe.
    pub unsafe fn observe_native_save_prompt(
        service: &IAttachmentExecute,
        parent: HWND,
    ) -> SavePromptObservation {
        if parent.0.is_null() {
            return SavePromptObservation::DeniedOrUnknown;
        }
        let policy =
            unsafe { (Interface::vtable(service).CheckPolicy)(Interface::as_raw(service)) };
        // Do not turn either DeniedOrUnknown or Enable into a claimed explicit
        // human selection. The caller handles a policy Enable path separately.
        if classify_policy_hresult(policy.0) != PolicyObservation::PromptRequired {
            return SavePromptObservation::DeniedOrUnknown;
        }
        let mut action = ATTACHMENT_ACTION_CANCEL;
        let hr = unsafe {
            (Interface::vtable(service).Prompt)(
                Interface::as_raw(service),
                parent,
                ATTACHMENT_PROMPT_SAVE,
                &mut action,
            )
        };
        classify_save_prompt(hr.0, action.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_policy_result_preserved() {
        assert_eq!(classify_policy_hresult(0), PolicyObservation::Enable);
        assert_eq!(
            classify_policy_hresult(1),
            PolicyObservation::PromptRequired
        );
        assert_eq!(
            classify_policy_hresult(2),
            PolicyObservation::DeniedOrUnknown
        );
        assert_eq!(
            classify_policy_hresult(0x80070005u32 as i32),
            PolicyObservation::DeniedOrUnknown
        );
    }
    #[test]
    fn prompt_only_exact_save_is_selection() {
        assert_eq!(
            classify_save_prompt(0, 1),
            SavePromptObservation::SaveSelected
        );
        assert_eq!(classify_save_prompt(0, 0), SavePromptObservation::Cancelled);
        for (hr, action) in [(0, 2), (0, 3), (1, 1), (2, 1), (-1, 1), (0, -1)] {
            assert_eq!(
                classify_save_prompt(hr, action),
                SavePromptObservation::DeniedOrUnknown
            );
        }
    }
}
