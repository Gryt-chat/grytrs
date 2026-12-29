use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use gryt_core::friend_list::{self as fl, Book, List};

pub struct Books {
    books: Mutex<HashMap<String, Book>>,
    lists: Mutex<HashMap<String, List>>,
    notified: Mutex<HashMap<String, Vec<String>>>,
}

pub fn store() -> &'static Books {
    static BOOKS: OnceLock<Books> = OnceLock::new();
    BOOKS.get_or_init(|| Books {
        books: Mutex::new(HashMap::new()),
        lists: Mutex::new(HashMap::new()),
        notified: Mutex::new(HashMap::new()),
    })
}

impl Books {
    pub fn first_notice(&self, host: &str, server_user_id: &str) -> bool {
        let mut notified = self.notified.lock().expect("friend notices");
        let seen = notified.entry(host.to_string()).or_default();
        if seen.iter().any(|id| id == server_user_id) {
            return false;
        }
        seen.push(server_user_id.to_string());
        true
    }

    // The guard's friends are always the ones confirmed here.
    fn tell_guard(&self, host: &str) {
        crate::let_in::store().set_friends(host, self.ids_on(host));
    }

    pub fn restore(&self, host: &str, book: Book, notified: Vec<String>) {
        self.books.lock().expect("friend books").entry(host.to_string()).or_insert(book);
        self.tell_guard(host);
        self.notified.lock().expect("friend notices").entry(host.to_string()).or_insert(notified);
    }

    pub fn saved(&self, host: &str) -> (Book, Vec<String>) {
        let book = self.books.lock().expect("friend books").get(host).cloned().unwrap_or_default();
        let notified = self.notified.lock().expect("friend notices").get(host).cloned().unwrap_or_default();
        (book, notified)
    }

    pub fn reconcile(&self, host: &str, list: List, now: i64) {
        let mut books = self.books.lock().expect("friend books");
        let book = books.entry(host.to_string()).or_default();
        fl::reconcile(book, &list, now);
        self.lists
            .lock()
            .expect("friend lists")
            .insert(host.to_string(), list);
        drop(books);
        self.tell_guard(host);
    }

    pub fn note_outbound(&self, host: &str, event: &str, server_user_id: &str, now: i64) {
        let mut books = self.books.lock().expect("friend books");
        let book = books.entry(host.to_string()).or_default();
        fl::note_outbound(book, event, server_user_id, now);
        drop(books);
        self.tell_guard(host);
        if matches!(event, "friend:remove" | "user:block") {
            crate::let_in::store().shut_out(host, server_user_id);
        }
    }

    pub fn confirm(&self, host: &str, person: &fl::Person, now: i64) {
        let mut books = self.books.lock().expect("friend books");
        fl::confirm(books.entry(host.to_string()).or_default(), person, now);
        drop(books);
        self.tell_guard(host);
    }

    pub fn forget_host(&self, host: &str) {
        self.lists.lock().expect("friend lists").remove(host);
    }

    pub fn ids_on(&self, host: &str) -> Vec<String> {
        self.books
            .lock()
            .expect("friend books")
            .get(host)
            .map(|b| b.friends.keys().cloned().collect())
            .unwrap_or_default()
    }

    pub fn groups(&self) -> (Vec<Entry>, Vec<Entry>, Vec<Entry>) {
        let books = self.books.lock().expect("friend books");
        let lists = self.lists.lock().expect("friend lists");
        let (mut incoming, mut unconfirmed, mut friends) =
            (Vec::new(), Vec::new(), Vec::new());
        for (host, list) in lists.iter() {
            let book = books.get(host).cloned().unwrap_or_default();
            for p in &list.incoming {
                incoming.push(Entry { host: host.clone(), person: p.clone() });
            }
            for p in &list.friends {
                let entry = Entry { host: host.clone(), person: p.clone() };
                if book.friends.contains_key(&p.server_user_id) {
                    friends.push(entry);
                } else {
                    unconfirmed.push(entry);
                }
            }
        }
        (incoming, unconfirmed, friends)
    }

    pub fn asked(&self, host: &str) -> Vec<Entry> {
        let lists = self.lists.lock().expect("friend lists");
        lists.get(host).into_iter().flat_map(|l| &l.outgoing).map(|p| Entry { host: host.into(), person: p.clone() }).collect()
    }

    pub fn person(&self, host: &str, server_user_id: &str) -> Option<fl::Person> {
        self.lists
            .lock()
            .expect("friend lists")
            .get(host)?
            .friends
            .iter()
            .find(|p| p.server_user_id == server_user_id)
            .cloned()
    }

    #[allow(dead_code)]
    pub fn state_of(&self, host: &str, server_user_id: &str) -> fl::State {
        let books = self.books.lock().expect("friend books");
        let lists = self.lists.lock().expect("friend lists");
        let empty = Book::default();
        fl::state(
            books.get(host).unwrap_or(&empty),
            lists.get(host),
            server_user_id,
        )
    }

    pub fn waiting_on(&self, host: &str, server_user_id: &str) -> Option<bool> {
        let lists = self.lists.lock().expect("friend lists");
        Some(lists.get(host)?.incoming.iter().any(|p| p.server_user_id == server_user_id))
    }

    pub fn nickname(&self, host: &str, server_user_id: &str) -> Option<String> {
        let lists = self.lists.lock().expect("friend lists");
        let list = lists.get(host)?;
        list.friends
            .iter()
            .chain(list.incoming.iter())
            .chain(list.outgoing.iter())
            .find(|p| p.server_user_id == server_user_id)
            .and_then(|p| p.nickname.clone())
            .filter(|n| !n.is_empty())
    }

    #[allow(dead_code)]
    pub fn count(&self) -> usize {
        self.lists
            .lock()
            .expect("friend lists")
            .values()
            .map(|l| l.friends.len() + l.incoming.len())
            .sum()
    }
}

#[derive(Debug, Clone)]
pub struct Entry {
    pub host: String,
    pub person: fl::Person,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_friend_list_fills_the_book_and_a_request_is_noticed_once() {
        let books = store();
        let person = |id: &str| fl::Person { server_user_id: id.into(), nickname: Some("Kari".into()), ..Default::default() };
        books.reconcile("h", List { friends: vec![person("a")], incoming: vec![person("b")], ..Default::default() }, 1);
        assert_eq!(books.nickname("h", "b").as_deref(), Some("Kari"));
        assert!(books.person("h", "a").is_some());
        assert!(books.first_notice("h", "b"));
        assert!(!books.first_notice("h", "b"));
    }

    #[test]
    fn a_restored_book_fills_only_an_empty_slot() {
        let books = store();
        let mut book = Book::default();
        book.asked.insert("x".into(), 1);
        books.restore("restored", book.clone(), vec!["n".into()]);
        books.restore("restored", Book::default(), Vec::new());
        assert_eq!(books.saved("restored"), (book, vec!["n".to_string()]));
        assert!(!books.first_notice("restored", "n"));
    }
}
