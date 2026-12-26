//! KITE 3. Bounded integer mailboxes owned by a cooperative scheduler.
use std::collections::{HashMap, VecDeque};

#[derive(Default)]
pub struct Channels {
    next: i64,
    open: HashMap<i64, Channel>,
}
struct Channel {
    capacity: usize,
    values: VecDeque<i64>,
    closed: bool,
}
impl Channels {
    pub fn create(&mut self, capacity: i64) -> Result<i64, &'static str> {
        if !(1..=4096).contains(&capacity) {
            return Err("Вместимость канала должна быть от 1 до 4096");
        }
        if self.open.len() >= 256 {
            return Err("Открыто слишком много каналов");
        }
        self.next = self
            .next
            .checked_add(1)
            .ok_or("Нет свободных номеров каналов")?;
        self.open.insert(
            self.next,
            Channel {
                capacity: capacity as usize,
                values: VecDeque::new(),
                closed: false,
            },
        );
        Ok(self.next)
    }
    pub fn send(&mut self, id: i64, value: i64) -> bool {
        let Some(ch) = self.open.get_mut(&id) else {
            return false;
        };
        if ch.closed || ch.values.len() == ch.capacity {
            return false;
        }
        ch.values.push_back(value);
        true
    }
    pub fn len_of(&self, id: i64) -> i64 {
        self.open.get(&id).map_or(0, |c| c.values.len() as i64)
    }
    pub fn close(&mut self, id: i64) -> bool {
        let Some(ch) = self.open.get_mut(&id) else {
            return false;
        };
        if ch.closed {
            return false;
        }
        ch.closed = true;
        if ch.values.is_empty() {
            self.open.remove(&id);
        }
        true
    }
    pub fn receive(&mut self, id: i64) -> Result<Option<i64>, &'static str> {
        let ch = self
            .open
            .get_mut(&id)
            .ok_or("Канал закрыт или не существует")?;
        let result = ch.values.pop_front();
        if ch.closed && ch.values.is_empty() {
            self.open.remove(&id);
        }
        Ok(result)
    }
}

/// Internal calls are reserved only under an async entry point.
pub fn intrinsic(name: &str) -> Option<&'static str> {
    Some(match name {
        "http_запуск" | "http_run" => "$web",
        "канал_создать" | "channel_new" => "$channel",
        "канал_отправить" | "channel_send" => "$send",
        "канал_получить" | "channel_receive" => "$receive",
        "канал_размер" | "channel_size" => "$size",
        "канал_закрыть" | "channel_close" => "$close",
        "отменить" | "cancel" => "$cancel",
        "задача_готова" | "task_ready" => "$ready",
        "ждать_до" | "wait_for_ms" => "$timed",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fifo_close_and_capacity() {
        let mut channels = Channels::default();
        for n in [-1, 0, 4097] {
            assert!(channels.create(n).is_err());
        }
        let id = channels.create(2).unwrap();
        assert_eq!(channels.receive(id), Ok(None));
        assert!(channels.send(id, 1) && channels.send(id, 2));
        assert!(!channels.send(id, 3));
        assert!(channels.close(id));
        assert!(!channels.send(id, 4));
        assert_eq!(channels.receive(id), Ok(Some(1)));
        assert_eq!(channels.receive(id), Ok(Some(2)));
        assert!(channels.receive(id).is_err());
        for _ in 0..300 {
            let next = channels.create(1).unwrap();
            assert!(channels.close(next));
        }
    }
}
