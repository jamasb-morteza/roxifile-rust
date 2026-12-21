//! Observe actual bridge sockets independently of saved route preferences.
use std::collections::BTreeMap;
use tokio::sync::watch;

#[derive(Clone, Default)]
pub(crate) struct TunnelActivity {
    direct: bool,
    sockets: BTreeMap<Option<i64>, usize>,
}

pub(crate) type ActivitySender = watch::Sender<TunnelActivity>;

impl TunnelActivity {
    pub(crate) fn channel(direct: bool) -> (ActivitySender, watch::Receiver<Self>) {
        watch::channel(Self {
            direct,
            sockets: BTreeMap::new(),
        })
    }

    pub(crate) fn opened(activity: &ActivitySender, id: Option<i64>) -> ActiveTunnel {
        activity.send_if_modified(|state| {
            let count = state.sockets.entry(id).or_default();
            *count += 1;
            *count == 1
        });
        ActiveTunnel {
            activity: activity.clone(),
            id,
        }
    }

    #[cfg(any(feature = "grammers-client", test))]
    pub(crate) fn snapshot(&self) -> (&'static str, Vec<i64>) {
        let ids: Vec<_> = self.sockets.keys().copied().flatten().collect();
        let mode = if !ids.is_empty() {
            "proxy"
        } else if !self.sockets.is_empty() {
            "external"
        } else if self.direct {
            "direct"
        } else {
            "idle"
        };
        (mode, ids)
    }

    pub(crate) fn use_proxy(activity: &ActivitySender) {
        activity.send_if_modified(|state| std::mem::take(&mut state.direct));
    }
}

pub(crate) struct ActiveTunnel {
    activity: ActivitySender,
    id: Option<i64>,
}

impl Drop for ActiveTunnel {
    fn drop(&mut self) {
        self.activity.send_if_modified(|state| {
            if let Some(count) = state.sockets.get_mut(&self.id) {
                *count -= 1;
                if *count == 0 {
                    state.sockets.remove(&self.id);
                    return true;
                }
            }
            false
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_last_socket_removes_a_profile_and_direct_mode_does_not_return() {
        let (tx, mut rx) = TunnelActivity::channel(true);
        assert_eq!(rx.borrow().snapshot(), ("direct", vec![]));
        TunnelActivity::use_proxy(&tx);
        let home = TunnelActivity::opened(&tx, Some(31));
        let media = TunnelActivity::opened(&tx, Some(17));
        assert_eq!(rx.borrow_and_update().snapshot(), ("proxy", vec![17, 31]));
        let duplicate = TunnelActivity::opened(&tx, Some(17));
        drop(media);
        assert!(!rx.has_changed().unwrap());
        drop(home);
        assert_eq!(rx.borrow().snapshot(), ("proxy", vec![17]));
        drop(duplicate);
        assert_eq!(rx.borrow().snapshot(), ("idle", vec![]));
        let operator = TunnelActivity::opened(&tx, None);
        assert_eq!(rx.borrow().snapshot(), ("external", vec![]));
        drop(operator);
        assert_eq!(rx.borrow().snapshot(), ("idle", vec![]));
    }
}
