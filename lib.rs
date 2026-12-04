//! RustOS: a tiny desktop OS in the browser. Window manager, apps and shell are all Rust.
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{Document, Event, HtmlElement, HtmlInputElement, HtmlTextAreaElement, KeyboardEvent, PointerEvent};

// Add an app: put it in this list and add an arm in `open_app`.
const APPS: [(&str, &str); 4] = [("Notes", "📝"), ("Calculator", "🧮"), ("Terminal", "💻"), ("Settings", "⚙️")];

thread_local! {
    static Z: Cell<u32> = Cell::new(1);
    static COUNT: Cell<i32> = Cell::new(0);
}

fn doc() -> Document {
    web_sys::window().unwrap().document().unwrap()
}

fn el(tag: &str, class: &str, text: &str) -> HtmlElement {
    let e = doc().create_element(tag).unwrap().dyn_into::<HtmlElement>().unwrap();
    e.set_class_name(class);
    e.set_text_content(Some(text));
    e
}

fn input() -> HtmlInputElement {
    doc().create_element("input").unwrap().dyn_into::<HtmlInputElement>().unwrap()
}

fn on<F: FnMut(Event) + 'static>(target: &web_sys::EventTarget, name: &str, f: F) {
    let cb = Closure::wrap(Box::new(f) as Box<dyn FnMut(Event)>);
    target.add_event_listener_with_callback(name, cb.as_ref().unchecked_ref()).unwrap();
    cb.forget();
}

fn store_get(key: &str) -> String {
    web_sys::window()
        .and_then(|w| w.local_storage().ok().flatten())
        .and_then(|s| s.get_item(key).ok().flatten())
        .unwrap_or_default()
}

fn store_set(key: &str, value: &str) {
    if let Some(s) = web_sys::window().and_then(|w| w.local_storage().ok().flatten()) {
        let _ = s.set_item(key, value);
    }
}

fn bump(w: &HtmlElement) {
    let z = Z.with(|z| {
        z.set(z.get() + 1);
        z.get()
    });
    let _ = w.style().set_property("z-index", &z.to_string());
}

fn px(w: &HtmlElement, prop: &str, v: i32) {
    let _ = w.style().set_property(prop, &format!("{}px", v));
}

// ---------- calculator engine ----------
fn eval(s: &str) -> Option<f64> {
    let mut nums: Vec<f64> = vec![];
    let mut ops: Vec<char> = vec![];
    let mut cur = String::new();
    for c in s.chars() {
        if c.is_ascii_digit() || c == '.' {
            cur.push(c);
        } else {
            if cur.is_empty() {
                return None;
            }
            nums.push(cur.parse().ok()?);
            cur.clear();
            ops.push(c);
        }
    }
    if cur.is_empty() {
        return None;
    }
    nums.push(cur.parse().ok()?);
    // multiplication and division first
    let mut n2 = vec![nums[0]];
    let mut o2: Vec<char> = vec![];
    for (i, &op) in ops.iter().enumerate() {
        let r = nums[i + 1];
        match op {
            '*' => *n2.last_mut()? *= r,
            '/' => *n2.last_mut()? /= r,
            _ => {
                o2.push(op);
                n2.push(r);
            }
        }
    }
    let mut acc = n2[0];
    for (i, &op) in o2.iter().enumerate() {
        if op == '+' {
            acc += n2[i + 1];
        } else {
            acc -= n2[i + 1];
        }
    }
    if acc.is_finite() {
        Some((acc * 1e10).round() / 1e10)
    } else {
        None
    }
}

// ---------- apps ----------
fn notes(body: &HtmlElement) {
    let t = doc().create_element("textarea").unwrap().dyn_into::<HtmlTextAreaElement>().unwrap();
    t.set_value(&store_get("notes"));
    t.set_placeholder("Type here (auto-saved)");
    let t2 = t.clone();
    on(&t, "input", move |_| store_set("notes", &t2.value()));
    body.append_child(&t).unwrap();
}

fn calculator(body: &HtmlElement) {
    let out = input();
    out.set_read_only(true);
    let keys = el("div", "keys", "");
    let expr = Rc::new(RefCell::new(String::new()));
    for k in "789/456*123-0.=+C".chars() {
        let b = el("button", "btn", &k.to_string());
        let (e, o) = (expr.clone(), out.clone());
        on(&b, "click", move |_| {
            let mut s = e.borrow_mut();
            match k {
                'C' => s.clear(),
                '=' => {
                    let r = eval(&s).map(|v| v.to_string()).unwrap_or_default();
                    *s = r;
                }
                c => s.push(c),
            }
            o.set_value(&s);
        });
        keys.append_child(&b).unwrap();
    }
    body.append_child(&out).unwrap();
    body.append_child(&keys).unwrap();
}

fn terminal(body: &HtmlElement) {
    let log = el("pre", "", "RustOS terminal. Type help\n");
    let inp = input();
    inp.set_placeholder("$");
    let (l, i, b) = (log.clone(), inp.clone(), body.clone());
    on(&inp, "keydown", move |e| {
        let Ok(k) = e.dyn_into::<KeyboardEvent>() else { return };
        if k.key() != "Enter" {
            return;
        }
        let line = i.value().trim().to_string();
        i.set_value("");
        let (cmd, arg) = match line.split_once(' ') {
            Some((c, a)) => (c, a.trim()),
            None => (line.as_str(), ""),
        };
        if cmd == "clear" {
            l.set_text_content(Some(""));
            return;
        }
        let out = match cmd {
            "" => String::new(),
            "help" => "help, date, echo <text>, apps, open <app>, uname, whoami, clear".to_string(),
            "date" => js_sys::Date::new_0().to_string().as_string().unwrap_or_default(),
            "echo" => arg.to_string(),
            "apps" => APPS.iter().map(|a| a.0).collect::<Vec<_>>().join(", "),
            "uname" => "RustOS 0.1 (wasm32)".to_string(),
            "whoami" => "user".to_string(),
            "open" => match APPS.iter().find(|a| a.0.eq_ignore_ascii_case(arg)) {
                Some(a) => {
                    open_app(a.0);
                    format!("Opened {}", a.0)
                }
                None => "App not found".to_string(),
            },
            _ => "Unknown command".to_string(),
        };
        let old = l.text_content().unwrap_or_default();
        l.set_text_content(Some(&format!("{}$ {}\n{}\n", old, line, out)));
        b.set_scroll_top(b.scroll_height());
    });
    body.append_child(&log).unwrap();
    body.append_child(&inp).unwrap();
}

fn settings(body: &HtmlElement) {
    for (name, cls) in [("Purple", ""), ("Green", "green"), ("Dark", "dark")] {
        let b = el("button", "btn", &format!("{} wallpaper", name));
        on(&b, "click", move |_| {
            doc().body().unwrap().set_class_name(cls);
            store_set("theme", cls);
        });
        body.append_child(&b).unwrap();
    }
}

// ---------- window manager ----------
fn open_app(name: &str) {
    let win = el("div", "win", "");
    let bar = el("div", "bar", "");
    let body = el("div", "body", "");
    let controls = el("div", "", "");
    let min = el("button", "", "–");
    let close = el("button", "", "✕");
    let icon = APPS.iter().find(|a| a.0 == name).map(|a| a.1).unwrap_or("");
    let task = el("button", "btn", &format!("{} {}", icon, name));

    controls.append_child(&min).unwrap();
    controls.append_child(&close).unwrap();
    bar.append_child(&el("b", "", name)).unwrap();
    bar.append_child(&controls).unwrap();
    win.append_child(&bar).unwrap();
    win.append_child(&body).unwrap();

    let n = COUNT.with(|c| {
        let v = c.get();
        c.set((v + 1) % 6);
        v
    });
    let width = web_sys::window().unwrap().inner_width().unwrap().as_f64().unwrap_or(800.0) as i32;
    px(&win, "left", (100 + 24 * n).min((width - 430).max(0)));
    px(&win, "top", 20 + 24 * n);

    {
        let w = win.clone();
        on(&win, "pointerdown", move |_| bump(&w));
    }
    {
        let w = win.clone();
        on(&min, "click", move |_| {
            let _ = w.style().set_property("display", "none");
        });
    }
    {
        let (w, t) = (win.clone(), task.clone());
        on(&close, "click", move |_| {
            w.remove();
            t.remove();
        });
    }
    {
        let w = win.clone();
        on(&task, "click", move |_| {
            let _ = w.style().set_property("display", "flex");
            bump(&w);
        });
    }

    // drag by the title bar
    let drag: Rc<Cell<Option<(i32, i32)>>> = Rc::new(Cell::new(None));
    {
        let (d, w, bar2) = (drag.clone(), win.clone(), bar.clone());
        on(&bar, "pointerdown", move |e| {
            if let Ok(p) = e.dyn_into::<PointerEvent>() {
                if let Some(t) = p.target().and_then(|t| t.dyn_into::<HtmlElement>().ok()) {
                    if t.tag_name() == "BUTTON" {
                        return;
                    }
                }
                d.set(Some((p.client_x() - w.offset_left(), p.client_y() - w.offset_top())));
                let _ = bar2.set_pointer_capture(p.pointer_id());
            }
        });
    }
    {
        let (d, w) = (drag.clone(), win.clone());
        on(&bar, "pointermove", move |e| {
            if let (Some((dx, dy)), Ok(p)) = (d.get(), e.dyn_into::<PointerEvent>()) {
                px(&w, "left", (p.client_x() - dx).max(0));
                px(&w, "top", (p.client_y() - dy).max(0));
            }
        });
    }
    for ev in ["pointerup", "pointercancel"] {
        let d = drag.clone();
        on(&bar, ev, move |_| d.set(None));
    }

    match name {
        "Notes" => notes(&body),
        "Calculator" => calculator(&body),
        "Terminal" => terminal(&body),
        "Settings" => settings(&body),
        _ => {}
    }

    doc().body().unwrap().append_child(&win).unwrap();
    doc().get_element_by_id("tasks").unwrap().append_child(&task).unwrap();
    bump(&win);
}

fn tick() {
    let d = js_sys::Date::new_0();
    if let Some(c) = doc().get_element_by_id("clock") {
        c.set_text_content(Some(&format!("{:02}:{:02}", d.get_hours(), d.get_minutes())));
    }
}

#[wasm_bindgen(start)]
pub fn start() {
    let d = doc();
    d.body().unwrap().set_class_name(&store_get("theme"));
    let icons = d.get_element_by_id("icons").unwrap();
    let menu = d.get_element_by_id("menu").unwrap().dyn_into::<HtmlElement>().unwrap();

    for (name, icon) in APPS {
        let b = el("button", "icon", "");
        b.set_inner_html(&format!("<span>{}</span>{}", icon, name));
        on(&b, "click", move |_| open_app(name));
        icons.append_child(&b).unwrap();

        let item = el("button", "btn", &format!("{} {}", icon, name));
        let m = menu.clone();
        on(&item, "click", move |_| {
            open_app(name);
            m.set_hidden(true);
        });
        menu.append_child(&item).unwrap();
    }

    let m = menu.clone();
    on(&d.get_element_by_id("start").unwrap(), "click", move |_| m.set_hidden(!m.hidden()));

    tick();
    let cb = Closure::wrap(Box::new(tick) as Box<dyn FnMut()>);
    web_sys::window()
        .unwrap()
        .set_interval_with_callback_and_timeout_and_arguments_0(cb.as_ref().unchecked_ref(), 1000)
        .unwrap();
    cb.forget();
}
