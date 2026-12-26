/// Limits the number of messages about the records of a metafile.
///
/// The smallest records have 6 bytes, so with a message for each of them a
/// file could flood the log.
#[derive(Clone, Debug, Default)]
pub struct LogLimit {
    messages: usize,
}

impl LogLimit {
    /// Real files have been seen with more than 60 messages.
    const MAX_MESSAGES: usize = 1000;

    /// Counts a message and returns whether it may be logged.
    pub fn allow(&mut self) -> bool {
        if self.messages < Self::MAX_MESSAGES {
            self.messages += 1;
            return true;
        }

        if self.messages == Self::MAX_MESSAGES {
            self.messages += 1;
            warn!("too many messages, omitting all that follow");
        }

        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allow_stops_at_the_limit() {
        let mut limit = LogLimit::default();

        for i in 0..LogLimit::MAX_MESSAGES {
            assert!(limit.allow(), "message {i}");
        }

        for i in 0..3 {
            assert!(!limit.allow(), "message {i} after the limit");
        }
    }
}
