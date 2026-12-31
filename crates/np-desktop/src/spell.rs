//! The spell checker on its own thread, and what it said so far. The window never waits for a word.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::time::{Duration, Instant};
use suite_platform::spell::Checker;

/// Runs on the checker's thread. None: there is no checker here.
pub type Make = Box<dyn FnOnce() -> Option<Box<dyn Checker>> + Send>;

/// So many words are remembered.
const MOST: usize = 50_000;

enum Ask {
    Check(String),
    Suggest(String),
    Add(String),
}

enum Answer {
    Checked(String, bool),
    Suggested(String, Vec<String>),
    Added(Result<(), String>),
}

pub struct Speller {
    ask: Sender<Ask>,
    answers: Receiver<Answer>,
    /// Word, and is it wrong? None: asked.
    known: RefCell<HashMap<String, Option<bool>>>,
    suggested: RefCell<HashMap<String, Option<Vec<String>>>>,
    /// Added or ignored here.
    fine: RefCell<HashSet<String>>,
    waiting: Cell<usize>,
    version: Cell<u64>,
    dead: Cell<bool>,
}

impl Speller {
    pub fn new(make: Make) -> Speller {
        let (ask, asked) = channel();
        let (tell, answers) = channel();
        std::thread::spawn(move || {
            // Made for the first word, so a start without text costs nothing.
            let Ok(mut next) = asked.recv() else { return };
            let Some(c) = make() else { return };
            loop {
                let a = match next {
                    Ask::Check(w) => { let wrong = c.wrong(&w); Answer::Checked(w, wrong) }
                    Ask::Suggest(w) => { let s = c.suggest(&w); Answer::Suggested(w, s) }
                    Ask::Add(w) => Answer::Added(c.add(&w)),
                };
                if tell.send(a).is_err() {
                    return;
                }
                next = match asked.recv() {
                    Ok(n) => n,
                    Err(_) => return,
                };
            }
        });
        Speller { ask, answers, known: RefCell::default(), suggested: RefCell::default(), fine: RefCell::default(), waiting: Cell::new(0), version: Cell::new(0), dead: Cell::new(false) }
    }

    fn send(&self, a: Ask) {
        if !self.dead.get() && self.ask.send(a).is_ok() {
            self.waiting.set(self.waiting.get() + 1);
        }
    }

    fn take(&self, a: Answer) -> Result<(), String> {
        self.waiting.set(self.waiting.get().saturating_sub(1));
        match a {
            Answer::Checked(w, wrong) => {
                // A right word changes nothing on the screen.
                self.version.set(self.version.get() + wrong as u64);
                self.known.borrow_mut().insert(w, Some(wrong));
            }
            Answer::Suggested(w, s) => {
                self.version.set(self.version.get() + 1);
                self.suggested.borrow_mut().insert(w, Some(s));
            }
            Answer::Added(r) => return r,
        }
        Ok(())
    }

    /// Answers are on their way.
    pub fn waits(&self) -> bool {
        self.waiting.get() > 0
    }

    /// Takes the answers that are there. An error: a word could not be added.
    pub fn poll(&self) -> Result<(), String> {
        let mut problem = Ok(());
        loop {
            match self.answers.try_recv() {
                Ok(a) => problem = problem.and(self.take(a)),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.dead.set(true);
                    self.waiting.set(0);
                    break;
                }
            }
        }
        if self.known.borrow().len() > MOST {
            self.known.borrow_mut().clear();
            self.suggested.borrow_mut().clear();
        }
        problem
    }

    /// There is a checker, or it is not known yet.
    pub fn works(&self) -> bool {
        !self.dead.get()
    }

    /// What was meant. None: the answer comes later, with another `version`.
    pub fn suggest(&self, word: &str) -> Option<Vec<String>> {
        if !self.works() {
            return Some(Vec::new());
        }
        if let Some(s) = self.suggested.borrow().get(word) {
            return s.clone();
        }
        self.suggested.borrow_mut().insert(word.into(), None);
        self.send(Ask::Suggest(word.into()));
        None
    }

    /// The same, but waits for it a moment: it takes a few milliseconds, and a menu needs its items at once.
    pub fn suggest_now(&self, word: &str) -> Vec<String> {
        let end = Instant::now() + Duration::from_millis(100);
        loop {
            if let Some(s) = self.suggest(word) {
                return s;
            }
            match self.answers.recv_timeout(end.saturating_duration_since(Instant::now())) {
                Ok(a) => _ = self.take(a),
                Err(RecvTimeoutError::Timeout) => return Vec::new(),
                Err(RecvTimeoutError::Disconnected) => self.dead.set(true),
            }
        }
    }

    /// No mark for this word until the app closes.
    pub fn ignore(&self, word: &str) {
        self.fine.borrow_mut().insert(word.into());
        self.version.set(self.version.get() + 1);
    }

    /// Into the user's dictionary in the system.
    pub fn add(&self, word: &str) {
        self.ignore(word);
        self.send(Ask::Add(word.into()));
    }
}

impl np_editor::Spelling for Speller {
    fn wrong(&self, word: &str) -> bool {
        if self.dead.get() || self.fine.borrow().contains(word) {
            return false;
        }
        if let Some(k) = self.known.borrow().get(word) {
            return *k == Some(true);
        }
        self.known.borrow_mut().insert(word.into(), None);
        self.send(Ask::Check(word.into()));
        false
    }

    fn version(&self) -> u64 {
        self.version.get()
    }
}
