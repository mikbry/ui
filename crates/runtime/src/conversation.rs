//! Presentation metadata for composed conversation views, text, images and
//! buttons. Slot identity survives utility-class edits and never depends on
//! parsing an author's class names.

use serde::{Deserialize, Serialize};

macro_rules! variants {
    ($name:ident { $first:ident => $default:literal $(, $other:ident => $value:literal)* }) => {
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
        #[serde(rename_all = "lowercase")]
        pub enum $name {
            #[default]
            $first,
            $($other),*
        }

        impl $name {
            pub fn as_str(self) -> &'static str {
                match self {
                    Self::$first => $default,
                    $(Self::$other => $value),*
                }
            }
        }
    };
}

variants!(MessageAlign { Start => "start", End => "end" });
variants!(BubbleVariant { Default => "default", Secondary => "secondary", Muted => "muted",
    Tinted => "tinted", Outline => "outline", Ghost => "ghost", Destructive => "destructive" });
variants!(ReactionSide { Bottom => "bottom", Top => "top" });
variants!(MarkerVariant { Default => "default", Separator => "separator", Border => "border" });
variants!(AttachmentState { Done => "done", Idle => "idle", Uploading => "uploading",
    Processing => "processing", Error => "error" });
variants!(AttachmentSize { Default => "default", Sm => "sm", Xs => "xs" });
variants!(AttachmentOrientation { Horizontal => "horizontal", Vertical => "vertical" });

/// The role of an existing primitive in a conversation. Visual alignment
/// never changes the logical child order used by keyboard and assistive UI.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ConversationSlot {
    MessageGroup,
    Message(MessageAlign),
    MessageAvatar,
    MessageContent(MessageAlign),
    MessageHeader,
    MessageFooter,
    BubbleGroup,
    Bubble(BubbleVariant, MessageAlign),
    BubbleContent(BubbleVariant),
    BubbleReactions(ReactionSide, MessageAlign),
    Marker(MarkerVariant),
    MarkerIcon,
    MarkerContent,
    AttachmentGroup,
    Attachment(AttachmentState, AttachmentSize, AttachmentOrientation),
    AttachmentMedia { image: bool },
    AttachmentContent,
    AttachmentTitle,
    AttachmentDescription,
    AttachmentActions,
    AttachmentAction,
    AttachmentTrigger,
}
