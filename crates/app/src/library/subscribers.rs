//! Telling several listeners that jobs changed, without waiting for any of them.
//!
//! A listener hears which job changed and asks the library for it. So a listener that falls
//! behind misses nothing by hearing once about a job that changed ten times, and what is waiting
//! for it is never longer than the list of jobs.

use std::{
    sync::{Arc, Condvar, Mutex, Weak},
    time::{Duration, Instant},
};

use indexmap::IndexMap;
use pt_domain::job::JobId;

use super::lock;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JobEvent {
    /// Created, or anything in it is different.
    Changed(JobId),
    Deleted(JobId),
}

#[derive(Debug, Default)]
struct Mailbox {
    inbox: Mutex<Inbox>,
    arrived: Condvar,
}

#[derive(Debug, Default)]
struct Inbox {
    /// True when the job was deleted. In the order in which they were first heard of.
    waiting: IndexMap<JobId, bool>,
    closed: bool,
}

impl Inbox {
    fn take(&mut self) -> Vec<JobEvent> {
        self.waiting
            .drain(..)
            .map(|(id, deleted)| match deleted {
                true => JobEvent::Deleted(id),
                false => JobEvent::Changed(id),
            })
            .collect()
    }
}

/// Hears about every job from the moment it was made until it is dropped.
#[derive(Debug)]
pub struct Subscription(Arc<Mailbox>);

impl Subscription {
    /// Waits for something to happen and gives everything that did, or `None` once the library
    /// is closed.
    pub fn wait(&self) -> Option<Vec<JobEvent>> {
        let mut inbox = lock(&self.0.inbox);
        loop {
            if !inbox.waiting.is_empty() {
                return Some(inbox.take());
            }
            if inbox.closed {
                return None;
            }
            inbox = self
                .0
                .arrived
                .wait(inbox)
                .unwrap_or_else(|error| error.into_inner());
        }
    }

    /// Like [`Subscription::wait`], but gives nothing if nothing happens in time.
    pub fn wait_timeout(&self, timeout: Duration) -> Option<Vec<JobEvent>> {
        let deadline = Instant::now() + timeout;
        let mut inbox = lock(&self.0.inbox);
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if !inbox.waiting.is_empty() || (left.is_zero() && !inbox.closed) {
                return Some(inbox.take());
            }
            if inbox.closed {
                return None;
            }
            inbox = self
                .0
                .arrived
                .wait_timeout(inbox, left)
                .unwrap_or_else(|error| error.into_inner())
                .0;
        }
    }
}

#[derive(Debug, Default)]
pub(super) struct Subscribers(Mutex<Vec<Weak<Mailbox>>>);

impl Subscribers {
    pub(super) fn subscribe(&self) -> Subscription {
        let mailbox = Arc::new(Mailbox::default());
        lock(&self.0).push(Arc::downgrade(&mailbox));
        Subscription(mailbox)
    }

    pub(super) fn changed(&self, id: &JobId) {
        self.tell(|inbox| {
            // An id is never used again: what was deleted stays deleted.
            inbox.waiting.entry(id.clone()).or_insert(false);
        });
    }

    pub(super) fn deleted(&self, id: &JobId) {
        self.tell(|inbox| {
            inbox.waiting.insert(id.clone(), true);
        });
    }

    pub(super) fn close(&self) {
        self.tell(|inbox| inbox.closed = true);
    }

    fn tell(&self, news: impl Fn(&mut Inbox)) {
        lock(&self.0).retain(|mailbox| {
            let Some(mailbox) = mailbox.upgrade() else {
                return false;
            };
            news(&mut lock(&mailbox.inbox));
            mailbox.arrived.notify_all();
            true
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(suffix: u16) -> JobId {
        JobId::new(20_261_224, 0, suffix)
    }

    #[test]
    fn what_waits_for_a_listener_is_one_event_per_job() {
        let subscribers = Subscribers::default();
        let listener = subscribers.subscribe();
        for _ in 0..1000 {
            subscribers.changed(&id(1));
            subscribers.changed(&id(2));
        }
        subscribers.deleted(&id(1));
        subscribers.changed(&id(1));
        assert_eq!(
            listener.wait(),
            Some(vec![JobEvent::Deleted(id(1)), JobEvent::Changed(id(2))])
        );
        assert_eq!(listener.wait_timeout(Duration::ZERO), Some(vec![]));
    }

    #[test]
    fn a_listener_that_left_is_forgotten_and_the_others_hear_the_end() {
        let subscribers = Subscribers::default();
        drop(subscribers.subscribe());
        let listener = subscribers.subscribe();
        subscribers.changed(&id(1));
        assert_eq!(lock(&subscribers.0).len(), 1);

        subscribers.close();
        assert_eq!(listener.wait(), Some(vec![JobEvent::Changed(id(1))]));
        assert_eq!(listener.wait(), None);
        assert_eq!(listener.wait_timeout(Duration::from_secs(60)), None);
    }
}
