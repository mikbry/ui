use mikui_runtime::conversation::ConversationSlot;
use wasm_bindgen::JsValue;
use web_sys::Element;

pub(super) fn attributes(el: &Element, slot: ConversationSlot) -> Result<(), JsValue> {
    use ConversationSlot::*;
    let name = match slot {
        MessageGroup => "message-group",
        Message(align) => {
            el.set_attribute("data-align", align.as_str())?;
            "message"
        }
        MessageAvatar => "message-avatar",
        MessageContent(_) => "message-content",
        MessageHeader => "message-header",
        MessageFooter => "message-footer",
        BubbleGroup => "bubble-group",
        Bubble(variant, align) => {
            el.set_attribute("data-variant", variant.as_str())?;
            el.set_attribute("data-align", align.as_str())?;
            "bubble"
        }
        BubbleContent(_) => "bubble-content",
        BubbleReactions(side, align) => {
            el.set_attribute("data-side", side.as_str())?;
            el.set_attribute("data-align", align.as_str())?;
            "bubble-reactions"
        }
        Marker(variant) => {
            el.set_attribute("data-variant", variant.as_str())?;
            "marker"
        }
        MarkerIcon => {
            el.set_attribute("aria-hidden", "true")?;
            "marker-icon"
        }
        MarkerContent => "marker-content",
        AttachmentGroup => "attachment-group",
        Attachment(state, size, orientation) => {
            el.set_attribute("data-state", state.as_str())?;
            el.set_attribute("data-size", size.as_str())?;
            el.set_attribute("data-orientation", orientation.as_str())?;
            "attachment"
        }
        AttachmentMedia { image } => {
            el.set_attribute("data-variant", if image { "image" } else { "icon" })?;
            if image {
                el.set_attribute("alt", "")?;
            }
            "attachment-media"
        }
        AttachmentContent => "attachment-content",
        AttachmentTitle => "attachment-title",
        AttachmentDescription => "attachment-description",
        AttachmentActions => "attachment-actions",
        AttachmentAction => "attachment-action",
        AttachmentTrigger => "attachment-trigger",
    };
    el.set_attribute("data-mikui-conversation", "")?;
    el.set_attribute("data-slot", name)
}
