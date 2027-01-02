//! Base UI documentation examples. Displayed source and terminal text from
//! shadcn/ui (MIT, viewer-reference/LICENSE.md).
use super::{viewer_icons::document, viewer_rows::Rows, viewer_rtl::localized};
use mikui_core::components::{
    code_block::{CodeAction, CodeLine, LineVariant},
    Bubble, Button, ButtonIconPosition, ButtonSize, CodeBlock, Collapsible, Tabs, Text, View,
};
use mikui_core::headless::ButtonVariant;
use mikui_runtime::conversation::{BubbleVariant, MessageAlign};

pub(super) fn examples() -> View {
    Rows::new(include_str!("../viewer-code-block-rows.json"))
        .sample("demo", demo())
        .sample("basic", basic())
        .sample("header", header())
        .sample("actions", actions())
        .sample("floating-actions", floating_actions())
        .sample("line-numbers", line_numbers())
        .sample("start-line", start_line())
        .sample("wrap", wrap())
        .sample("highlighted-lines", highlighted_lines())
        .sample("diff", diff())
        .sample("height", height())
        .sample("show-more", show_more())
        .sample("show-more-scroll", show_more_scroll())
        .sample("size", size())
        .sample("destructive", destructive())
        .sample("trace", trace())
        .sample("tabs", tabs())
        .sample("chat", chat())
        .sample("typeset", typeset())
        .sample("rtl", rtl())
        .sample("highlighting", highlighting())
        .sample("languages", languages())
        .sample("ansi", ansi())
        .sample("streaming", streaming())
        .sample("markdown", markdown())
        .finish()
}

fn column() -> View {
    View::new().class("w-full max-w-112 flex flex-col gap-4")
}
fn icon(label: &str, path: &str) -> Button {
    Button::new("")
        .accessible_name(label)
        .size(ButtonSize::IconXs)
        .variant(ButtonVariant::Ghost)
        .icon(ButtonIconPosition::Start, document(path))
}
fn copy(block: CodeBlock) -> CodeBlock {
    block.action(CodeAction::Copy,icon("Copy",r#"<path d="M10 8h10a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H10a2 2 0 0 1-2-2V10a2 2 0 0 1 2-2Z"/><path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2"/>"#))
}
fn tools(block: CodeBlock) -> CodeBlock {
    copy(
        block
            .action(
                CodeAction::Wrap,
                icon(
                    "Wrap lines",
                    r#"<path d="M3 6h18M3 12h15a3 3 0 0 1 0 6h-4m2-2-2 2 2 2M3 18h6"/>"#,
                ),
            )
            .action(
                CodeAction::Download,
                icon(
                    "Download",
                    r#"<path d="M12 3v12m-5-5 5 5 5-5M4 16v4h16v-4"/>"#,
                ),
            ),
    )
}
fn replay_button() -> Button {
    Button::new("Replay")
        .size(ButtonSize::Sm)
        .variant(ButtonVariant::Outline)
}
fn replay(block: CodeBlock) -> CodeBlock {
    block.action(CodeAction::Replay, replay_button())
}
fn patch(source: &str) -> CodeBlock {
    CodeBlock::lines(source.lines().map(|line| {
        let mut item = CodeLine::parse(line.get(1..).unwrap_or_default(), "tsx");
        item.variant = match line.as_bytes().first() {
            Some(b'+') => LineVariant::Added,
            Some(b'-') => LineVariant::Removed,
            _ => LineVariant::Default,
        };
        item
    }))
    .copy_value(source)
}
fn question(label: &str) -> Bubble {
    Bubble::new(label)
        .rhea()
        .variant(BubbleVariant::Muted)
        .align(MessageAlign::End)
}
fn words(text: &str) -> Text {
    Text::new(text).class("w-full text-sm")
}

fn demo() -> View {
    let source = r##"import { streamText } from "ai"

export async function POST(request: Request) {
  const { messages } = await request.json()

  const result = streamText({
    model: "anthropic/claude-sonnet-4.5",
    system: "You are a helpful assistant. Answer in one short paragraph.",
    messages,
  })

  return result.toUIMessageStreamResponse()
}"##;
    column().child(tools(
        CodeBlock::highlighted(source, "ts")
            .highlight_lines(6..=10)
            .title("app/api/chat/route.ts")
            .line_numbers(1),
    ))
}

fn basic() -> View {
    let source = r##"$ pnpm build
> next build

 ✓ Compiled successfully in 4.2s
 ✓ Generating static pages (12/12)

Route (app)                Size  First Load JS
┌ ○ /                    1.9 kB         112 kB
├ ○ /_not-found           993 B         103 kB
└ ƒ /api/chat             141 B         102 kB"##;
    column().child(CodeBlock::new(source))
}

fn header() -> View {
    let source = r##"$ pnpm add ai @ai-sdk/react zod
Packages: +14
Progress: resolved 412, reused 398, downloaded 14, added 14, done
Done in 2.8s using pnpm v10.18.0"##;
    column().child(copy(
        CodeBlock::new(source)
            .title("Terminal")
            .copy_value("pnpm add ai @ai-sdk/react zod"),
    ))
}

fn actions() -> View {
    let source = r##"$ pnpm lint
apps/web/components/message-list.tsx
  18:22  error  'messages' is possibly 'undefined'. Add a guard before calling map  @typescript-eslint/no-unsafe-call
  42:7   warning  React Hook React.useEffect has a missing dependency: 'scrollToBottom'  react-hooks/exhaustive-deps

✖ 2 problems (1 error, 1 warning)"##;
    column().child(tools(CodeBlock::new(source).title("Terminal").wrap(true)))
}

fn floating_actions() -> View {
    let source = r##"$ pnpm add ai @ai-sdk/react zod
Progress: resolved 412, reused 398, downloaded 14, added 14, done
dependencies:
+ @ai-sdk/react 3.0.12
+ ai 6.0.12
+ zod 4.1.12
Done in 2.8s using pnpm v10.18.0"##;
    column().child(copy(CodeBlock::new(source)))
}

fn line_numbers() -> View {
    let source = r##"{
  "name": "chat",
  "private": true,
  "scripts": {
    "dev": "next dev",
    "build": "next build"
  }
}"##;
    column().child(CodeBlock::new(source).line_numbers(1))
}

fn start_line() -> View {
    let source = r##"  if (!session) {
    redirect("/login")
  }

  const projects = await db.project.findMany({
    where: { ownerId: session.user.id },
    orderBy: { updatedAt: "desc" },
  })

  return <ProjectList projects={projects} />
}"##;
    column().child(
        CodeBlock::highlighted(source, "tsx")
            .line_numbers(995)
            .title("app/dashboard/page.tsx"),
    )
}

fn wrap() -> View {
    let source = r##"Error: The model "anthropic/claude-sonnet-4.5" returned an error: Request too large. The prompt is 212,431 tokens and the context window is 200,000 tokens. Remove some messages or summarize the conversation and try again."##;
    column()
        .child(CodeBlock::new(source))
        .child(CodeBlock::new(source).wrap(true))
}

fn highlighted_lines() -> View {
    let source = r##"export default {
  experimental: {
    reactCompiler: true,
    viewTransition: true,
  },
  images: {
    remotePatterns: [{ hostname: "avatars.githubusercontent.com" }],
  },
}"##;
    column().child(
        CodeBlock::lines(source.lines().enumerate().map(|(i, line)| {
            let mut row = CodeLine::parse(line, "text");
            if matches!(i, 2 | 3) {
                row.variant = LineVariant::Highlighted;
            }
            row
        }))
        .line_numbers(1),
    )
}

fn diff() -> View {
    let source = r##" export function Greeting({ name }: { name: string }) {
-  return <p>Hello, {name}</p>
+  return <p className="text-sm text-muted-foreground">
+    Hello, {name}!
+  </p>
 }"##;
    column().child(copy(patch(source).title("components/greeting.tsx")))
}

fn height() -> View {
    let logs = (0..40)
        .map(|i| {
            format!(
                "[{:02}] GET /api/chat 200 in {}ms",
                i + 1,
                12 + (i * 7) % 40
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    let source = logs.as_str();
    column().child(copy(CodeBlock::new(source).title("Logs").max_height(192)))
}

fn show_more() -> View {
    let source = r##""use client"

import * as React from "react"
import { useChat } from "@ai-sdk/react"

import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"

export function Chat() {
  const [input, setInput] = React.useState("")
  const { messages, sendMessage, status } = useChat()

  return (
    <div className="flex flex-col gap-4">
      {messages.map((message) => (
        <div key={message.id}>
          {message.parts.map((part, index) =>
            part.type === "text" ? <p key={index}>{part.text}</p> : null
          )}
        </div>
      ))}
      <form
        onSubmit={(event) => {
          event.preventDefault()
          sendMessage({ text: input })
          setInput("")
        }}
      >
        <Input value={input} onChange={(event) => setInput(event.target.value)} />
        <Button disabled={status !== "ready"}>Send</Button>
      </form>
    </div>
  )
}"##;
    column().child(
        copy(
            CodeBlock::highlighted(source, "tsx")
                .title("components/chat.tsx")
                .line_numbers(1),
        )
        .show_more(256, None),
    )
}

fn show_more_scroll() -> View {
    let source = r##""use client"

import * as React from "react"
import { useChat } from "@ai-sdk/react"

import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"

export function Chat() {
  const [input, setInput] = React.useState("")
  const { messages, sendMessage, status } = useChat()

  return (
    <div className="flex flex-col gap-4">
      {messages.map((message) => (
        <div key={message.id}>
          {message.parts.map((part, index) =>
            part.type === "text" ? <p key={index}>{part.text}</p> : null
          )}
        </div>
      ))}
      <form
        onSubmit={(event) => {
          event.preventDefault()
          sendMessage({ text: input })
          setInput("")
        }}
      >
        <Input value={input} onChange={(event) => setInput(event.target.value)} />
        <Button disabled={status !== "ready"}>Send</Button>
      </form>
    </div>
  )
}"##;
    column().child(
        copy(
            CodeBlock::highlighted(source, "tsx")
                .title("components/chat.tsx")
                .line_numbers(1),
        )
        .show_more(256, Some(384)),
    )
}

fn size() -> View {
    let source = r##"$ pnpm add ai @ai-sdk/react zod
Progress: resolved 412, reused 398, downloaded 14, added 14, done
Done in 2.8s using pnpm v10.18.0"##;
    [false, true].into_iter().fold(column(), |v, small| {
        v.child(copy(
            CodeBlock::new(source)
                .title("Terminal")
                .small(small)
                .wrap(true),
        ))
    })
}

fn destructive() -> View {
    let source = r##"TypeError: Cannot read properties of undefined (reading 'map')
    at MessageList (components/message-list.tsx:18:22)
    at renderWithHooks (react-dom.development.js:16305:18)"##;
    column().child(copy(
        CodeBlock::new(source)
            .title("Error")
            .destructive(true)
            .wrap(true),
    ))
}

fn trace() -> View {
    column()
        .child(
            Collapsible::new("Ran node --version")
                .quiet_trigger()
                .default_open(true)
                .child(
                    CodeBlock::new(
                        r##"$ node --version
v24.18.0"##,
                    )
                    .small(true)
                    .destructive(false)
                    .wrap(true)
                    .max_height(256),
                ),
        )
        .child(
            Collapsible::new("Failed to run pnpm dev")
                .quiet_trigger()
                .default_open(true)
                .child(
                    CodeBlock::new(
                        r##"$ pnpm dev
Error: listen EADDRINUSE: address already in use :::3000
    at Server.setupListenHandle [as _listen2] (node:net:1908:16)"##,
                    )
                    .small(true)
                    .destructive(true)
                    .wrap(true)
                    .max_height(256),
                ),
        )
}

fn tabs() -> View {
    column().child(
        Tabs::new()
            .class("w-full")
            .tab(
                "route.ts",
                copy(
                    CodeBlock::highlighted(
                        r##"import { streamText } from "ai"

export async function POST(request: Request) {
  const { messages } = await request.json()
  const result = streamText({ model: "anthropic/claude-sonnet-4.5", messages })

  return result.toUIMessageStreamResponse()
}"##,
                        "ts",
                    )
                    .title("app/api/chat/route.ts")
                    .line_numbers(1),
                ),
            )
            .tab(
                "chat.tsx",
                copy(
                    CodeBlock::highlighted(
                        r##""use client"

import { useChat } from "@ai-sdk/react"

export function Chat() {
  const { messages } = useChat()

  return <MessageList messages={messages} />
}"##,
                        "tsx",
                    )
                    .title("components/chat.tsx")
                    .line_numbers(1),
                ),
            )
            .tab(
                ".env.local",
                copy(
                    CodeBlock::highlighted(r##"AI_GATEWAY_API_KEY=your-api-key"##, "bash")
                        .title(".env.local")
                        .line_numbers(1),
                ),
            ),
    )
}

fn chat() -> View {
    let source = r##"import { streamText } from "ai"

export async function POST(request: Request) {
  const { messages } = await request.json()

  const result = streamText({
    model: "anthropic/claude-sonnet-4.5",
    messages,
  })

  return result.toUIMessageStreamResponse()
}"##;
    column()
        .child(question("How do I stream a response?"))
        .child(words("Create a route handler that returns the stream:"))
        .child(copy(
            CodeBlock::highlighted(source, "ts").title("app/api/chat/route.ts"),
        ))
        .child(words("The client reads it with useChat."))
}

fn typeset() -> View {
    let source = r##"import { streamText } from "ai"

export async function POST(request: Request) {
  const { messages } = await request.json()
  const result = streamText({ model: "anthropic/claude-sonnet-4.5", messages })

  return result.toUIMessageStreamResponse()
}"##;
    column().child(words("Create a route handler that calls streamText and returns the stream to the client.")).child(copy(CodeBlock::highlighted(source,"ts").title("app/api/chat/route.ts").line_numbers(1))).child(words("The useChat hook reads the stream on the client and renders the answer while it is written."))
}

fn rtl() -> View {
    let source = r##"pnpm add ai @ai-sdk/react zod
pnpm dev"##;
    localized(|lang| {
        let (title, description) = match lang {
            "ar" => ("الطرفية", "ثبّت الحزم، ثم شغّل خادم التطوير."),
            "he" => ("מסוף", "התקן את החבילות, ואז הפעל את שרת הפיתוח."),
            _ => (
                "Terminal",
                "Install the packages, then start the dev server.",
            ),
        };
        column().child(words(description)).child(copy(
            CodeBlock::highlighted(source, "bash")
                .ghost_actions()
                .line_numbers(1)
                .title(title),
        ))
    })
}

fn highlighting() -> View {
    let source = r##"{
  "location": "San Francisco",
  "temperature": 18,
  "unit": "celsius",
  "conditions": ["fog", "wind"]
}"##;
    column().child(CodeBlock::highlighted(source, "json").title("getWeather output"))
}

fn languages() -> View {
    column()
        .child(
            CodeBlock::highlighted(
                r##"@import "tailwindcss";

:root {
  --radius: 0.625rem;
}"##,
                "css",
            )
            .title("app/globals.css"),
        )
        .child(
            CodeBlock::highlighted(
                r##"def greet(name: str) -> str:
    return f"Hello, {name}!""##,
                "python",
            )
            .title("main.py"),
        )
        .child(
            CodeBlock::highlighted(
                r##"A language that is not in the list renders as plain text."##,
                "text",
            )
            .title("notes.txt"),
        )
}

fn ansi() -> View {
    let source="$ pnpm test\n\x1b[32m✓\x1b[39m src/format.test.ts \x1b[2m(4 tests)\x1b[22m\n\x1b[32m✓\x1b[39m src/parse.test.ts \x1b[2m(7 tests)\x1b[22m\n\x1b[31m✗\x1b[39m src/stream.test.ts \x1b[2m(3 tests | 1 failed)\x1b[22m\n\n\x1b[31mAssertionError: expected 'hello' to be 'hello world'\x1b[39m\n\nTests  \x1b[31m1 failed\x1b[39m | \x1b[32m13 passed\x1b[39m (14)";
    column().child(copy(
        CodeBlock::highlighted(source, "ansi")
            .title("Terminal")
            .wrap(true),
    ))
}

fn streaming() -> View {
    column()
        .child(copy(
            CodeBlock::highlighted(
                r##"export function useDebounce<T>(value: T, delay = 300) {
  const [debounced, setDebounced] = React.useState(value)

  React.useEffect(() => {
    const timeout = setTimeout(() => setDebounced(value), delay)
    return () => clearTimeout(timeout)
  }, [value, delay])

  return debounced
}"##,
                "ts",
            )
            .title("hooks/use-debounce.ts")
            .line_numbers(1),
        ).action(
            CodeAction::Replay,
            replay_button().icon(
                ButtonIconPosition::Start,
                document(
                    r#"<path d="M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8"/><path d="M3 3v5h5"/>"#,
                ),
            ),
        ))
        .child(copy(CodeBlock::highlighted(
            r##"pnpm dlx shadcn@latest add code-block"##,
            "bash",
        )))
        .child(copy(
            patch(
                r##" export function Search() {
   const [query, setQuery] = React.useState("")
-  const results = useSearch(query)
+  const debounced = useDebounce(query, 300)
+  const results = useSearch(debounced)

   return <SearchResults results={results} />
 }"##,
            )
            .title("components/search.tsx")
            .line_numbers(1),
        ))
        .child(copy(
            CodeBlock::highlighted(
                r##"import { streamText } from "ai"

export async function POST(request: Request) {
  const { messages } = await request.json()

  const result = streamText({
    model: "anthropic/claude-sonnet-4.5",
    messages,
  })

  return result.toUIMessageStreamResponse()
}"##,
                "ts",
            )
            .title("app/api/chat/route.ts")
            .line_numbers(1),
        ))
        .child(copy(
            CodeBlock::highlighted(r##"AI_GATEWAY_API_KEY=your-api-key"##, "bash")
                .title(".env.local"),
        ))
}

fn markdown() -> View {
    let source = r##"export function useDebounce<T>(value: T, delay = 300) {
  const [debounced, setDebounced] = React.useState(value)

  React.useEffect(() => {
    const timeout = setTimeout(() => setDebounced(value), delay)
    return () => clearTimeout(timeout)
  }, [value, delay])

  return debounced
}"##;
    // Replay stays an action of the block: only its own actions can start it.
    View::new().class("w-full max-w-112 min-h-112 flex flex-col gap-4 py-6").child(question("How do I debounce a search input in React?"))
 .child(words("Wrap the value in a useDebounce hook. It returns the latest value once it stops changing for delay milliseconds."))
 .child(replay(copy(CodeBlock::highlighted(source,"tsx").title("tsx"))))
 .child(words("Pass the debounced value to your fetch instead of the raw input."))
}

#[cfg(all(target_arch = "wasm32", feature = "webgpu-canvas"))]
pub(super) fn debug_canvas(handle: &mikui_web::canvas::CanvasHandle) -> String {
    use mikui_core::components::code_block::CodeBlockMount;
    handle.inspect(|tree, layouts| {
        let blocks = layouts.iter().filter_map(|layout| {
            let block = tree.binding::<CodeBlockMount>(layout.node)?;
            let controls = block.controls.iter().filter_map(|(action, id)| {
                let rect = layouts.iter().find(|item| item.node == *id)?.rect;
                Some(serde_json::json!({"action": format!("{action:?}"), "x": rect.center().x, "y": rect.center().y}))
            }).collect::<Vec<_>>();
            let block_body = layouts.iter().find(|item| item.node == block.body)?;
            let rect = layout.rect;
            let scroll = handle.text_scroll_offset(block_body.node);
            Some(serde_json::json!({"title":block.state.title,"start":block.state.first,"lines":block.state.lines.len(),
              "wrap":block.state.wrap,"expanded":block.state.expanded,"controls":controls,"x":rect.origin.x,"y":rect.origin.y,
              "width":rect.size.width,"height":rect.size.height,"scroll":scroll,"revealed":block.state.revealed}))
        }).collect::<Vec<_>>();
        serde_json::to_string(&blocks).unwrap()
    })
}
