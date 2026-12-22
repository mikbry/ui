import { MessageActionsDemo } from "./examples/message-actions"
import { MessageAttachmentDemo } from "./examples/message-attachment"
import { MessageAvatarDemo } from "./examples/message-avatar"
import { MessageDemo } from "./examples/message-demo"
import { MessageGroupDemo } from "./examples/message-group"
import { MessageHeaderFooterDemo } from "./examples/message-header-footer"

export const messageExamples = {
  demo: <MessageDemo />,
  avatar: <MessageAvatarDemo />,
  group: <MessageGroupDemo />,
  "header-footer": <MessageHeaderFooterDemo />,
  actions: <MessageActionsDemo />,
  attachment: <MessageAttachmentDemo />,
}
