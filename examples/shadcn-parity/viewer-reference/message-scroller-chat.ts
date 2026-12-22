type TranscriptMessage = {
  id: string
  role: "user" | "assistant"
  parts: ReadonlyArray<{ type: "text"; text: string }>
}

// The pinned examples use createChat to assemble fixed messages. Keep that
// builder local so the transcript needs no AI SDK or transport.
export function createChat() {
  const messages: TranscriptMessage[] = []
  const chat = {
    user(text: string, options?: { id: string }) {
      add("user", text, options?.id)
      return chat
    },
    assistant(text: string) {
      add("assistant", text)
      return chat
    },
    get() {
      return messages.slice()
    },
  }

  function add(role: TranscriptMessage["role"], text: string, id = `${role}-${messages.length + 1}`) {
    messages.push({ id, role, parts: [{ type: "text", text }] })
  }

  return chat
}

export function getMessageText(message: TranscriptMessage) {
  return message.parts.map(part => part.text).join("")
}
