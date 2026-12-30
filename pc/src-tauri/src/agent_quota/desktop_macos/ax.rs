//! Local read-only AX primitives. No focus changes, prompts, browser priming,
//! value writes or action calls. Don't change the global messaging timeout.
use accessibility::{AXAttribute, AXUIElement};
use accessibility_sys::{
    kAXErrorAttributeUnsupported, kAXErrorNoValue, kAXErrorSuccess, AXUIElementCopyAttributeValues,
    AXUIElementGetPid, AXUIElementRef,
};
use core_foundation::{
    array::CFArray,
    base::{CFType, TCFType},
    boolean::CFBoolean,
    string::CFString,
    url::CFURL,
};
use std::time::{Duration, Instant};

#[derive(Clone)]
pub(super) struct Node(AXUIElement);

impl Node {
    pub(super) fn app(pid: i32) -> Option<Self> {
        let node = Self(AXUIElement::application(pid));
        node.0.set_messaging_timeout(0.04).ok()?;
        node.same_process(pid).then_some(node)
    }

    pub(super) fn same_process(&self, pid: i32) -> bool {
        let mut current = 0;
        // SAFETY: the element and output pointer are valid throughout the call.
        let result = unsafe { AXUIElementGetPid(self.0.as_concrete_TypeRef(), &mut current) };
        result == kAXErrorSuccess && current == pid
    }

    fn attr(&self, key: &str) -> Option<CFType> {
        self.0
            .attribute(&AXAttribute::new(&CFString::new(key)))
            .ok()
    }

    fn string(&self, key: &str, limit: isize) -> Option<String> {
        let value = self.attr(key)?;
        let s = value.downcast::<CFString>().or_else(|| {
            (key == "AXURL").then(|| value.downcast::<CFURL>().map(|url| url.get_string()))?
        })?;
        (s.char_len() <= limit)
            .then(|| s.to_string().trim().to_owned())
            .filter(|s| !s.is_empty())
    }

    pub(super) fn role(&self) -> Option<String> {
        self.string("AXRole", 40)
    }
    pub(super) fn name(&self) -> Option<String> {
        self.string("AXDescription", 64)
            .or_else(|| self.string("AXTitle", 64))
    }
    pub(super) fn url(&self) -> Option<String> {
        self.string("AXURL", 512)
    }
    pub(super) fn static_text(&self) -> Option<String> {
        self.string("AXValue", 256).or_else(|| self.name())
    }
    pub(super) fn flag(&self, key: &str) -> bool {
        self.attr(key)
            .and_then(|v| v.downcast::<CFBoolean>())
            .is_some_and(bool::from)
    }

    fn children(&self, attribute: &str, limit: isize) -> Option<Vec<Self>> {
        let key = CFString::new(attribute);
        let mut ptr = std::ptr::null();
        // SAFETY: AX returns an owned CFArray on success. Bound the copy
        // before asking the target app and reject truncation or non-AX children.
        let result = unsafe {
            AXUIElementCopyAttributeValues(
                self.0.as_concrete_TypeRef(),
                key.as_concrete_TypeRef(),
                0,
                limit + 1,
                &mut ptr,
            )
        };
        if result == kAXErrorNoValue || result == kAXErrorAttributeUnsupported {
            return Some(Vec::new());
        }
        // Empty Chromium groups can reject a slice starting at index zero.
        // Confirm that the list is actually empty, never skip a failed branch.
        if result == accessibility_sys::kAXErrorIllegalArgument {
            let mut count = 0;
            let code = unsafe {
                accessibility_sys::AXUIElementGetAttributeValueCount(
                    self.0.as_concrete_TypeRef(),
                    key.as_concrete_TypeRef(),
                    &mut count,
                )
            };
            if code == kAXErrorSuccess && count == 0 {
                return Some(Vec::new());
            }
        }
        if result != kAXErrorSuccess || ptr.is_null() {
            stage!("children unavailable");
            return None;
        }
        let array: CFArray<CFType> = unsafe { CFArray::wrap_under_create_rule(ptr) };
        if array.len() > limit {
            stage!("too many children");
            return None;
        }
        array
            .iter()
            .map(|v| {
                if v.type_of() != AXUIElement::type_id() {
                    return None;
                }
                // SAFETY: the checked element is retained independently of the array.
                let child =
                    unsafe { AXUIElement::wrap_under_get_rule(v.as_CFTypeRef() as AXUIElementRef) };
                child.set_messaging_timeout(0.04).ok()?;
                Some(Self(child))
            })
            .collect()
    }

    pub(super) fn windows(&self) -> Option<Vec<Self>> {
        self.children("AXWindows", 6)
    }
}

pub(super) struct Probe {
    until: Instant,
    remaining: usize,
}
impl Probe {
    pub(super) fn new() -> Self {
        Self {
            until: Instant::now() + Duration::from_millis(1200),
            remaining: 320,
        }
    }
    pub(super) fn in_time(&self) -> bool {
        Instant::now() < self.until
    }
    // Visit structural nodes first. A callback must explicitly permit descent.
    // No generic text enumeration, and no implicit descent into embedded frames.
    pub(super) fn walk(
        &mut self,
        root: &Node,
        depth: u8,
        visit: &mut impl FnMut(&Node, &str) -> Option<bool>,
    ) -> Option<()> {
        if depth == 0 {
            return Some(());
        }
        if !self.in_time() {
            return None;
        }
        for item in root.children("AXChildren", 48)? {
            self.remaining = self.remaining.checked_sub(1)?;
            if !self.in_time() {
                return None;
            }
            let role = item.role()?;
            if visit(&item, &role)? {
                self.walk(&item, depth - 1, visit)?;
            }
        }
        self.in_time().then_some(())
    }
}
