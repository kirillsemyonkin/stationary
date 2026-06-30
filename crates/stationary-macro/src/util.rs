use regex::Regex;

use crate::lazy_map::LazyMap;

pub fn regex(regex: &str) -> &'static Regex {
    static RE: LazyMap<String, Regex> = LazyMap::new();
    RE.get_or_insert_with(regex.to_string(), |regex| {
        Regex::new(regex).unwrap()
    })
}

pub trait IntoRegex {
    fn into_regex(self) -> &'static Regex;
}

impl IntoRegex for &'static Regex {
    fn into_regex(self) -> &'static Regex { self }
}

impl IntoRegex for char {
    fn into_regex(self) -> &'static Regex {
        regex(&format!(
            "{}+",
            regex::escape(&self.to_string())
        ))
    }
}

impl IntoRegex for &str {
    fn into_regex(self) -> &'static Regex { regex(&regex::escape(self)) }
}

pub trait StrRegexUtil: Sized {
    fn is_some(&self) -> bool;

    fn shift(&mut self, at: usize) -> Option<Self>;

    fn shift_starting(&mut self, regex: impl IntoRegex) -> Option<Self>;
}

impl StrRegexUtil for &str {
    fn is_some(&self) -> bool { !self.is_empty() }

    fn shift(&mut self, at: usize) -> Option<Self> {
        if at > self.len() {
            return None;
        }
        let at = self.ceil_char_boundary(at);
        let (head, tail) = self.split_at_checked(at)?;
        *self = tail;
        Some(head)
    }

    fn shift_starting(&mut self, regex: impl IntoRegex) -> Option<Self> {
        self.shift(
            regex
                .into_regex()
                .find(self)
                .filter(|x| x.start() == 0)?
                .end(),
        )
    }
}

pub trait Triable {
    fn is_valid(&self) -> bool;

    type MapInvalid<T>;
    fn map_invalid<T>(self) -> Self::MapInvalid<T>;

    type Unwrap;
    fn unwrap(self) -> Self::Unwrap;
}

impl Triable for bool {
    fn is_valid(&self) -> bool { *self }

    type MapInvalid<T> = bool;
    fn map_invalid<T>(self) -> Self::MapInvalid<T> { false }

    type Unwrap = bool;
    fn unwrap(self) -> Self::Unwrap { self }
}

impl<S> Triable for Option<S> {
    fn is_valid(&self) -> bool { self.is_some() }

    type MapInvalid<T> = Option<T>;
    fn map_invalid<T>(self) -> Self::MapInvalid<T> { None::<T> }

    type Unwrap = S;
    fn unwrap(self) -> Self::Unwrap { self.unwrap() }
}

impl<S, E> Triable for Result<S, E> {
    fn is_valid(&self) -> bool { self.is_ok() }

    type MapInvalid<T> = Result<T, E>;
    fn map_invalid<T>(self) -> Self::MapInvalid<T> {
        Err::<T, E>(match self {
            Ok(_) => panic!("Expected Err"),
            Err(e) => e,
        })
    }

    type Unwrap = S;
    fn unwrap(self) -> Self::Unwrap { self.unwrap_or_else(|_| panic!("Could not unwrap result")) }
}

pub enum TriState<T, E> {
    Null,
    Good(T),
    Bad(E),
}

impl<T, E> TriState<T, E> {
    pub fn from_option(o: Option<T>) -> Self {
        match o {
            Some(t) => Good(t),
            None => Null,
        }
    }

    pub fn from_result(r: Result<T, E>) -> Self {
        match r {
            Ok(t) => Good(t),
            Err(e) => Bad(e),
        }
    }

    pub fn into_result_option(self) -> Result<Option<T>, E> {
        match self {
            Null => Ok(None),
            Good(t) => Ok(Some(t)),
            Bad(e) => Err(e),
        }
    }
}

use TriState::Bad;
use TriState::Good;
use TriState::Null;

impl<S, E> Triable for TriState<S, E> {
    fn is_valid(&self) -> bool { matches!(self, Good(_)) }

    type MapInvalid<T> = TriState<T, E>;
    fn map_invalid<T>(self) -> Self::MapInvalid<T> {
        match self {
            Null => Null,
            Good(_) => panic!("Expected Bad"),
            Bad(e) => Bad(e),
        }
    }

    type Unwrap = S;
    fn unwrap(self) -> Self::Unwrap {
        match self {
            Null => panic!("Expected Good"),
            Good(s) => s,
            Bad(_) => panic!("Expected Good"),
        }
    }
}

pub trait Save: Clone {
    fn save<T: Triable>(&mut self, callback: impl FnOnce(&mut Self) -> T) -> T;
}

impl<X: Clone> Save for X {
    fn save<T: Triable>(&mut self, callback: impl FnOnce(&mut Self) -> T) -> T {
        let old = self.clone();
        let state = callback(self);
        if !state.is_valid() {
            *self = old;
        }
        state
    }
}
