//! The objects that handles refer to, and the interfaces that virtual ones do.

use std::cmp::Ordering;
use std::rc::Rc;
use std::sync::Arc;

use astli_sema::Value;

use super::code::*;
use super::eval::Cx;
use super::run::World;

/// After how many new ones it is looked for those that nobody holds any more.
const OFTEN: usize = 1000;

/// What is there of each class and each interface as it runs.
#[derive(Default)]
pub struct Objects {
    pub classes: Vec<Class>,
    pub views: Vec<Viewed>,
    all: Vec<Object>,
    /// Those of each class that nobody holds.
    free: Vec<Vec<usize>>,
    /// How many may be made until they are looked for.
    left: usize,
}

struct Object {
    /// Held by the object itself and by every handle of it, which is how it is
    /// known that there is none left.
    handle: Arc<usize>,
    of: Of,
    /// The first variable of the instance that made it.
    home: usize,
}

enum Of {
    /// Its class, and the first of its variables.
    Class(u32, usize),
    /// Where its signals are.
    Interface(u32, Rc<[Option<usize>]>),
}

impl World {
    /// Where the variable or signal `field` is of what the handle refers to.
    pub fn field(&mut self, handle: &Value, field: u32) -> Option<(Arc<usize>, usize)> {
        let Value::Handle(Some(at)) = handle else {
            self.fail("a member of a handle that is `null`".to_string());
            return None;
        };
        let cell = match &self.objects.all[**at].of {
            Of::Class(_, first) => Some(first + field as usize),
            Of::Interface(_, signals) => signals[field as usize],
        };
        if cell.is_none() {
            self.fail("a signal that this interface has no value of".to_string());
        }
        Some((at.clone(), cell?))
    }

    /// What is run for a call, the first variable of the instance it is run in,
    /// and the object that it is called on.
    pub fn callee(&mut self, cx: Cx, callee: &Callee) -> Option<(CodeId, usize, Option<Value>)> {
        let (object, code) = match callee {
            Callee::Code(code) => return Some((*code, cx.at.base, None)),
            Callee::Method(code, object) => (object, Ok(*code)),
            Callee::Virtual(name, object) => (object, Err(name)),
        };
        let object = self.eval(cx, object);
        let Value::Handle(Some(at)) = &object else {
            self.fail("a method of a handle that is `null`".to_string());
            return None;
        };
        let Object { of, home, .. } = &self.objects.all[**at];
        let home = *home;
        let code = match (code, of) {
            (Ok(code), _) => Some(code),
            (Err(name), Of::Class(class, _)) => {
                let methods = &self.objects.classes[*class as usize].methods;
                methods.get(name).copied()
            }
            _ => None,
        };
        if code.is_none() {
            self.fail("a method that only a class extending this one has".to_string());
        }
        Some((code?, home, Some(object)))
    }

    /// A new object of the class there, made by the instance that begins at
    /// `home`.
    pub fn object(&mut self, class: u32, home: usize) -> Value {
        if self.objects.left == 0 {
            self.sweep();
        }
        self.objects.left -= 1;
        let fields = self.objects.classes[class as usize].fields.clone();
        let free = self.objects.free.get_mut(class as usize);
        let at = if let Some(at) = free.and_then(|free| free.pop()) {
            let object = &mut self.objects.all[at];
            object.home = home;
            let Of::Class(_, first) = object.of else {
                unreachable!("it was one of the class");
            };
            for (place, value) in fields.into_iter().enumerate() {
                self.cells[first + place].value = value;
            }
            at
        } else {
            let of = Of::Class(class, self.more(fields));
            self.refers(of, home)
        };
        Value::Handle(Some(self.objects.all[at].handle.clone()))
    }

    fn refers(&mut self, of: Of, home: usize) -> usize {
        let at = self.objects.all.len();
        self.objects.all.push(Object {
            handle: Arc::new(at),
            of,
            home,
        });
        at
    }

    /// The interface `view` of the instance that begins at `home`.
    pub fn interface(&mut self, view: u32, home: usize) -> Value {
        let is_it =
            |it: &Object| it.home == home && matches!(it.of, Of::Interface(of, _) if of == view);
        let at = match self.objects.all.iter().position(is_it) {
            Some(at) => at,
            None => {
                let signals = &self.objects.views[view as usize].signals;
                let cells = signals.iter().map(|it| it.map(|it| home + it as usize));
                let of = Of::Interface(view, cells.collect());
                self.refers(of, home)
            }
        };
        Value::Handle(Some(self.objects.all[at].handle.clone()))
    }

    /// Frees the objects that nobody holds.
    fn sweep(&mut self) {
        let Objects {
            all, free, classes, ..
        } = &mut self.objects;
        let mut held = 0;
        free.iter_mut().for_each(Vec::clear);
        for (at, object) in all.iter().enumerate() {
            let Of::Class(class, first) = object.of else {
                continue;
            };
            if Arc::strong_count(&object.handle) > 1 {
                held += 1;
                continue;
            }
            let class = class as usize;
            // What it holds may be free the next time.
            for place in 0..classes[class].fields.len() {
                self.cells[first + place].value = Value::Real(0.0);
            }
            if free.len() <= class {
                free.resize_with(class + 1, Vec::new);
            }
            free[class].push(at);
        }
        self.objects.left = OFTEN.max(held);
    }

    /// Whether the handle may be given to one of `class`.
    pub fn fits(&self, handle: &Value, class: u32) -> bool {
        match handle {
            Value::Handle(Some(at)) => match self.objects.all[**at].of {
                Of::Class(of, _) => self.objects.classes[of as usize].bases.contains(&class),
                Of::Interface(..) => false,
            },
            _ => true,
        }
    }
}

/// How the keys of an associative array are ordered.
pub fn order(a: &Value, b: &Value) -> Ordering {
    match (a, b) {
        (Value::Bits(a), Value::Bits(b)) => a.compare(b).unwrap_or(Ordering::Equal),
        (Value::String(a), Value::String(b)) => a.cmp(b),
        (Value::Handle(a), Value::Handle(b)) => a.cmp(b),
        _ => Ordering::Equal,
    }
}

/// Where `key` is among the elements of an associative array, each a key and
/// what it holds, or where it would be.
pub fn find(items: &[Value], key: &Value) -> Result<usize, usize> {
    items.binary_search_by(|item| match item {
        Value::Struct(item) => order(&item[0], key),
        _ => Ordering::Equal,
    })
}
