//! Page actions operate on stable browser target IDs, not the order of tabs.
use super::*;
use std::collections::HashMap;

// CSS pixel viewport shared by the inspector, input events and screenshots.
const VIEWPORT: (u32, u32) = (1280, 800);
const INSPECT: &str = r#"(() => {
 const nodes = [...document.querySelectorAll('a,button,input,textarea,select,summary,[role],[contenteditable=true],[tabindex],[onclick]')].filter(el => el.getClientRects().length);
 const elements = nodes.map((el,i) => {
    const ref = START_REF+i;
    el.setAttribute('data-room-ref',String(ref));
    return {ref,tag:el.tagName,type:el.type||'',text:el.innerText||el.getAttribute('aria-label')||el.placeholder||el.title||'',
      href:el.href,options:el.options && [...el.options].map(o=>({value:o.value,text:o.text}))};
 });
 return {title:document.title,text:document.body?.innerText || '',elements};
})()"#;

pub(super) struct Pages {
    pub(super) cdp: cdp::Connection,
    tabs: Vec<V>,
    sessions: HashMap<String, String>,
    active: String,
    next_ref: u64,
}

impl Pages {
    pub(super) fn start(stop: Arc<AtomicBool>) -> Result<Self> {
        let mut pages = Self {
            cdp: cdp::Connection::open(stop)?,
            tabs: vec![],
            sessions: HashMap::new(),
            active: String::new(),
            next_ref: 1,
        };
        pages.refresh()?;
        Ok(pages)
    }

    fn refresh(&mut self) -> Result<()> {
        let response = self.cdp.call("", "Target.getTargets", json!({}))?;
        let mut found = Vec::new();
        for target in response["targetInfos"]
            .as_array()
            .context("Missing browser tabs")?
        {
            if target["type"] != "page" || target["subtype"] == "prerender" {
                continue;
            }
            let id = text(target, "targetId");
            if !self.tabs.iter().any(|tab| tab["id"] == id)
                && (self.active.is_empty() || target["openerId"].is_string())
            {
                self.active = id.to_owned();
            }
            found.push(json!({"id":id,"url":target["url"],"title":target["title"]}));
        }
        self.sessions
            .retain(|id, _| found.iter().any(|t| t["id"] == id.as_str()));
        if !found.iter().any(|t| t["id"] == self.active) {
            self.active = found
                .first()
                .map(|t| text(t, "id"))
                .unwrap_or_default()
                .to_owned();
        }
        for t in &mut found {
            t["active"] = json!(t["id"] == self.active);
        }
        self.tabs = found;
        Ok(())
    }

    fn attach(&mut self, id: &str) -> Result<String> {
        if let Some(session) = self.sessions.get(id) {
            return Ok(session.clone());
        }
        let reply = self.cdp.call(
            "",
            "Target.attachToTarget",
            json!({"targetId":id,"flatten":true}),
        )?;
        let session = reply["sessionId"]
            .as_str()
            .context("Browser did not attach")?
            .to_owned();
        self.cdp.call(&session, "Page.enable", json!({}))?;
        self.cdp.call(
            &session,
            "Emulation.setDeviceMetricsOverride",
            json!({"width":VIEWPORT.0,"height":VIEWPORT.1,"deviceScaleFactor":1,"mobile":false}),
        )?;
        self.sessions.insert(id.to_owned(), session.clone());
        Ok(session)
    }

    fn status(&self, id: &str) -> V {
        let tab = self.tabs.iter().find(|t| t["id"] == id).unwrap_or(&V::Null);
        let dialog = self
            .sessions
            .get(id)
            .and_then(|session| self.cdp.dialogs.get(session));
        json!({"running":true,"page":id,"active_page":self.active,"pages":self.tabs,"url":tab["url"],"title":tab["title"],"dialog":dialog,"width":VIEWPORT.0,"height":VIEWPORT.1})
    }

    pub(super) fn act(&mut self, action: &str, args: &V) -> Result<V> {
        self.refresh()?;
        let specified = text(args, "page");
        let mut id = if specified.is_empty() {
            self.active.clone()
        } else {
            specified.to_owned()
        };
        ensure!(
            specified.is_empty() || self.tabs.iter().any(|t| t["id"] == specified),
            "That page was closed"
        );
        if action == "new_page" || (action == "open" && id.is_empty()) {
            let target = self
                .cdp
                .call("", "Target.createTarget", json!({"url":"about:blank"}))?;
            id = target["targetId"]
                .as_str()
                .context("Could not create page")?
                .to_owned();
            self.active.clone_from(&id);
        }
        if action == "status" {
            return Ok(self.status(&id));
        }
        ensure!(!id.is_empty(), "Open a page first");
        if action == "close_page" {
            self.cdp
                .call("", "Target.closeTarget", json!({"targetId":id}))?;
            self.refresh()?;
            return Ok(self.status(&self.active));
        }
        let session = self.attach(&id)?;
        let s = &session;
        if self.cdp.dialogs.contains_key(s) && action != "dialog" {
            if action == "view" {
                return Ok(self.status(&id));
            }
            bail!("Answer the open dialog first")
        }
        let mut extra = V::Null;
        match action {
            "open" | "new_page" => {
                let url = text(args, "url");
                if action == "open" || !url.is_empty() {
                    ensure!(!url.is_empty(), "Enter an address");
                    let nav = self.cdp.call(s, "Page.navigate", json!({"url":url}))?;
                    if let Some(error) = nav["errorText"].as_str() {
                        bail!("{error}")
                    }
                    if let Some(loader) = nav["loaderId"].as_str() {
                        self.wait_for_document(s, loader)?;
                    }
                }
            }
            "select_page" => {
                self.cdp
                    .call("", "Target.activateTarget", json!({"targetId":id}))?;
                self.active.clone_from(&id);
            }
            "reload" => {
                self.cdp.call(s, "Page.reload", json!({}))?;
            }
            "back" | "forward" => {
                let h = self.cdp.call(s, "Page.getNavigationHistory", json!({}))?;
                let next = h["currentIndex"].as_i64().context("No history")?
                    + if action == "back" { -1 } else { 1 };
                let index = usize::try_from(next).context("No earlier page")?;
                let entry = h["entries"][index]["id"]
                    .as_i64()
                    .context("No further page")?;
                self.cdp
                    .call(s, "Page.navigateToHistoryEntry", json!({"entryId":entry}))?;
            }
            "inspect" => {
                extra = self
                    .cdp
                    .evaluate(s, &INSPECT.replace("START_REF", &self.next_ref.to_string()))?;
                self.next_ref += extra["elements"].as_array().map_or(0, Vec::len) as u64;
            }
            "view" | "screenshot" => {
                let snap = self.cdp.call(
                    s,
                    "Page.captureScreenshot",
                    json!({"format":"jpeg","fromSurface":true}),
                )?;
                if let Some(data) = snap["data"].as_str() {
                    extra = json!({"image":data})
                } else if action == "screenshot" {
                    bail!("No image returned")
                }
            }
            "dialog" => {
                self.cdp.call(
                    s,
                    "Page.handleJavaScriptDialog",
                    json!({"accept":args["accept"]==true,"promptText":value(args)}),
                )?;
            }
            "key" => self.key(s, args)?,
            "click" | "type" | "select" | "scroll" => self.interact(s, action, args)?,
            _ => bail!("Unknown browser action: {action}"),
        }
        self.refresh()?;
        let mut status = self.status(&id);
        if let V::Object(values) = extra {
            for (key, val) in values {
                status[key] = val;
            }
        }
        Ok(status)
    }

    fn wait_for_document(&mut self, s: &str, loader: &str) -> Result<()> {
        // A navigation response can arrive before the old document is replaced.
        // Wait for the committed document, without waiting on background fetches.
        const DOCUMENT_POLL: Duration = Duration::from_millis(20);
        loop {
            let frame = self.cdp.call(s, "Page.getFrameTree", json!({}))?;
            if self.cdp.dialogs.contains_key(s) {
                return Ok(());
            }
            let root = &frame["frameTree"]["frame"];
            if root["loaderId"] == loader {
                self.cdp.evaluate(s,"document.readyState === 'loading' ? new Promise(done => document.addEventListener('DOMContentLoaded',()=>done(true),{once:true})) : true")?;
                return Ok(());
            }
            if root["unreachableUrl"].is_string() {
                bail!("Could not load the page")
            }
            let state = self.cdp.call(s, "Page.getNavigationHistory", json!({}))?;
            if state["currentIndex"].is_null() {
                return Ok(());
            }
            thread::park_timeout(DOCUMENT_POLL);
        }
    }

    fn interact(&mut self, s: &str, action: &str, args: &V) -> Result<()> {
        let mut point = args.clone();
        if let Some(id) = args["ref"].as_u64() {
            let locate = format!(r#"document.querySelector('[data-room-ref="{id}"]')"#);
            if action == "select" {
                let choice = serde_json::to_string(value(args))?;
                let changed=self.cdp.evaluate(s,&format!(r#"(()=>{{const e={locate};if(!e || !e.options)return false;
                    const opt=[...e.options].find(o=>o.value==={choice}||o.text==={choice});if(!opt)return false;
                    e.value=opt.value; for(const type of ['input','change'])e.dispatchEvent(new Event(type,{{bubbles:true}}));return true;}})()"#))?;
                ensure!(changed == true, "Select an existing option");
                return Ok(());
            }
            point=self.cdp.evaluate(s,&format!(r#"(()=>{{const e={locate};if(!e)return null;e.scrollIntoView({{block:'center'}});e.focus();const r=e.getBoundingClientRect();return {{x:r.x+r.width/2,y:r.y+r.height/2}}}})()"#))?;
            ensure!(!point.is_null(), "The page changed. Inspect again")
        }
        ensure!(action != "select", "Specify the select element reference");
        if action == "scroll" {
            let x = point["x"].as_f64().unwrap_or(f64::from(VIEWPORT.0) / 2.);
            let y = point["y"].as_f64().unwrap_or(f64::from(VIEWPORT.1) / 2.);
            self.cdp.call(
                s,
                "Input.dispatchMouseEvent",
                json!({"type":"mouseWheel","x":x,"y":y,"deltaX":0,"deltaY":args["delta"]}),
            )?;
        } else if action == "click" || (args["ref"].is_null() && point["x"].is_number()) {
            let x = point["x"]
                .as_f64()
                .context("Choose a reference or x and y")?;
            let y = point["y"]
                .as_f64()
                .context("Choose a reference or x and y")?;
            for phase in ["mousePressed", "mouseReleased"] {
                self.cdp.call(
                    s,
                    "Input.dispatchMouseEvent",
                    json!({"type":phase,"x":x,"y":y,"button":"left","clickCount":1}),
                )?;
            }
        }
        if action == "type" {
            self.cdp
                .call(s, "Input.insertText", json!({"text":value(args)}))?;
        }
        Ok(())
    }

    fn key(&mut self, s: &str, args: &V) -> Result<()> {
        let key = args["key"]
            .as_str()
            .filter(|v| !v.is_empty())
            .context("Choose a key")?;
        let code = match key {
            "Enter" => 13,
            "Tab" => 9,
            "Backspace" => 8,
            "Delete" => 46,
            "Escape" => 27,
            "ArrowLeft" => 37,
            "ArrowUp" => 38,
            "ArrowRight" => 39,
            "ArrowDown" => 40,
            "Home" => 36,
            "End" => 35,
            "PageUp" => 33,
            "PageDown" => 34,
            _ => key
                .chars()
                .next()
                .filter(char::is_ascii_alphanumeric)
                .map_or(0, |ch| u32::from(ch.to_ascii_uppercase())),
        };
        let modifiers = args["modifiers"].as_u64().unwrap_or_default();
        for phase in ["keyDown", "keyUp"] {
            let mut event =
                json!({"type":phase,"key":key,"windowsVirtualKeyCode":code,"modifiers":modifiers});
            if phase == "keyDown" && modifiers & 7 == 0 {
                if key == "Enter" {
                    event["text"] = json!("\r");
                } else if key.chars().count() == 1 {
                    event["text"] = json!(key);
                }
            }
            self.cdp.call(s, "Input.dispatchKeyEvent", event)?;
        }
        Ok(())
    }
}
fn value(args: &V) -> &str {
    args["text"].as_str().unwrap_or_default()
}
