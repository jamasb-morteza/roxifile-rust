//! Upload lifecycle reducer. Commands are accepted only after the caller
//! has verified their corresponding durable or remote evidence.

use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UploadState {
    Queued,
    Transferring,
    Paused,
    RetryWaiting,
    ReadyToPublish,
    Publishing,
    Verifying,
    NeedsReview,
    CancellationRequested,
    Completed,
    Cancelled,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UploadEvent {
    Start,
    PauseAfterDrain,
    RetryAfterDrain,
    Resume,
    PartsReady,
    BeginPublication,
    PublicationObserved,
    VerificationCommitted,
    RequestCancellation,
    CancellationSettled,
    PublicationUncertain,
    ReconciledAbsent,
    ReconciledPublished,
    FailBeforePublication,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("upload event {event:?} is not valid in state {state:?}")]
pub struct InvalidTransition {
    pub state: UploadState,
    pub event: UploadEvent,
}

impl UploadState {
    pub const fn is_terminal(self) -> bool {
        matches!(self, Self::Completed | Self::Cancelled | Self::Failed)
    }

    /// Does not authorize an operation. The worker must also hold a valid
    /// fence and satisfy the persistence, integrity and authorization gates.
    pub fn transition(self, event: UploadEvent) -> Result<Self, InvalidTransition> {
        use UploadEvent as E;
        use UploadState as S;

        let next = match self {
            S::Queued => match event {
                E::Start => Some(S::Transferring),
                E::RequestCancellation => Some(S::CancellationRequested),
                E::FailBeforePublication => Some(S::Failed),
                _ => None,
            },
            S::Transferring => match event {
                E::PauseAfterDrain => Some(S::Paused),
                E::RetryAfterDrain => Some(S::RetryWaiting),
                E::PartsReady => Some(S::ReadyToPublish),
                E::RequestCancellation => Some(S::CancellationRequested),
                E::FailBeforePublication => Some(S::Failed),
                _ => None,
            },
            S::Paused | S::RetryWaiting => match event {
                E::Resume => Some(S::Transferring),
                E::RequestCancellation => Some(S::CancellationRequested),
                E::FailBeforePublication => Some(S::Failed),
                _ => None,
            },
            S::ReadyToPublish => match event {
                E::BeginPublication => Some(S::Publishing),
                E::RequestCancellation => Some(S::CancellationRequested),
                E::FailBeforePublication => Some(S::Failed),
                _ => None,
            },
            S::Publishing => match event {
                E::PublicationObserved => Some(S::Verifying),
                E::PublicationUncertain => Some(S::NeedsReview),
                _ => None,
            },
            S::Verifying => match event {
                E::VerificationCommitted => Some(S::Completed),
                E::PublicationUncertain => Some(S::NeedsReview),
                _ => None,
            },
            S::NeedsReview => match event {
                E::ReconciledAbsent => Some(S::ReadyToPublish),
                E::ReconciledPublished => Some(S::Verifying),
                _ => None,
            },
            S::CancellationRequested => match event {
                E::CancellationSettled => Some(S::Cancelled),
                _ => None,
            },
            S::Completed | S::Cancelled | S::Failed => None,
        };

        next.ok_or(InvalidTransition { state: self, event })
    }
}

#[cfg(test)]
mod tests {
    use super::{UploadEvent as E, UploadState as S};

    const STATES: [S; 12] = [
        S::Queued,
        S::Transferring,
        S::Paused,
        S::RetryWaiting,
        S::ReadyToPublish,
        S::Publishing,
        S::Verifying,
        S::NeedsReview,
        S::CancellationRequested,
        S::Completed,
        S::Cancelled,
        S::Failed,
    ];
    const EVENTS: [E; 14] = [
        E::Start,
        E::PauseAfterDrain,
        E::RetryAfterDrain,
        E::Resume,
        E::PartsReady,
        E::BeginPublication,
        E::PublicationObserved,
        E::VerificationCommitted,
        E::RequestCancellation,
        E::CancellationSettled,
        E::PublicationUncertain,
        E::ReconciledAbsent,
        E::ReconciledPublished,
        E::FailBeforePublication,
    ];

    fn run(events: &[E]) -> S {
        events
            .iter()
            .fold(S::Queued, |state, &event| state.transition(event).unwrap())
    }

    #[test]
    fn upload_completes_only_after_verification_commit() {
        let path = [
            E::Start,
            E::PartsReady,
            E::BeginPublication,
            E::PublicationObserved,
            E::VerificationCommitted,
        ];
        assert_eq!(run(&path[..4]), S::Verifying);
        assert_eq!(run(&path), S::Completed);
        for state in STATES {
            assert_eq!(
                state.transition(E::VerificationCommitted).is_ok(),
                state == S::Verifying
            );
        }
    }

    #[test]
    fn pause_and_retry_require_explicit_resume() {
        assert_eq!(run(&[E::Start, E::PauseAfterDrain]), S::Paused);
        assert_eq!(run(&[E::Start, E::RetryAfterDrain]), S::RetryWaiting);
        for state in [S::Paused, S::RetryWaiting] {
            assert!(state.transition(E::PartsReady).is_err());
            assert_eq!(state.transition(E::Resume).unwrap(), S::Transferring);
        }
    }

    #[test]
    fn cancellation_waits_for_settlement() {
        for state in [
            S::Queued,
            S::Transferring,
            S::Paused,
            S::RetryWaiting,
            S::ReadyToPublish,
        ] {
            let cancelling = state.transition(E::RequestCancellation).unwrap();
            assert_eq!(cancelling, S::CancellationRequested);
            assert!(!cancelling.is_terminal());
            assert!(cancelling.transition(E::BeginPublication).is_err());
            assert_eq!(cancelling.transition(E::CancellationSettled).unwrap(), S::Cancelled);
        }
    }

    #[test]
    fn publication_uncertainty_requires_reconciliation_before_retry() {
        for state in [S::Publishing, S::Verifying] {
            assert!(state.transition(E::RequestCancellation).is_err());
            assert!(state.transition(E::FailBeforePublication).is_err());
            let review = state.transition(E::PublicationUncertain).unwrap();
            assert_eq!(review, S::NeedsReview);
            assert!(review.transition(E::BeginPublication).is_err());
            assert!(review.transition(E::VerificationCommitted).is_err());
            assert_eq!(review.transition(E::ReconciledAbsent).unwrap(), S::ReadyToPublish);
            assert_eq!(review.transition(E::ReconciledPublished).unwrap(), S::Verifying);
        }
    }

    #[test]
    fn terminal_states_never_reopen() {
        for state in [S::Completed, S::Cancelled, S::Failed] {
            assert!(state.is_terminal());
            for event in EVENTS {
                assert!(state.transition(event).is_err());
            }
        }
    }

    #[test]
    fn only_ready_state_may_begin_publication_and_only_settled_cancel_may_cancel() {
        for state in STATES {
            assert_eq!(
                state.transition(E::BeginPublication).is_ok(),
                state == S::ReadyToPublish
            );
            assert_eq!(
                state.transition(E::CancellationSettled).is_ok(),
                state == S::CancellationRequested
            );
        }
    }
}
