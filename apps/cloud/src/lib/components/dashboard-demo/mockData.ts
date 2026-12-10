export type Panel = "Files" | "Preview" | "Context" | "Search" | "Messages" | "Workflows" | "Git";
export type Message = {
  user?: boolean;
  sender?: string;
  time: string;
  text: string;
  workflow?: boolean;
  mark?: "Todo" | "Bookmarks";
};
type Thread = {
  title: string;
  messages: Message[];
  turns: { prompt: Message; reply: Message }[];
};

type Topic = Thread & { kind: "Topic" };
export type Bot = Thread & { kind: "Bot"; topics: Topic[]; color: string };
type Session = Thread & {
  kind: "Session";
  client: "codex" | "claude-code";
  workspace: string;
  status: "Completed" | "Working" | "Waiting for input";
};
export type Conversation = Bot | Topic | Session;

export const previewUrl = "http://localhost:5173/projects";
export const workflow = "Review the project directory";
export const files: Record<string, string> = {
  "notes/directory-review.md": [
    "# Directory review",
    "Three projects are ready for the team walkthrough.",
    "## Before the walkthrough",
    "- Keep active projects at the top.",
    "- Include the owner and next milestone on every row.",
    "## Checks",
    "| View | Result |",
    "| --- | --- |",
    "| Desktop | 3 projects |",
    "| Empty workspace | Create-project prompt |",
  ].join("\n"),
  "notes/keyboard-check.md": [
    "# Keyboard check",
    "Tab through the directory from the search field.",
    "- Press Enter to open the focused project.",
    "- Press Escape to return to the list.",
    "> Focus returns to the project you opened.",
  ].join("\n"),
};
function turn(time: string, prompt: string, reply: string) {
  return { prompt: { time, text: prompt, user: true }, reply: { time, text: reply } };
}

const topics: Topic[] = [
  {
    title: "Directory layout",
    kind: "Topic",
    turns: [
      turn(
        "9:52 AM",
        "Keep the owner visible.",
        "At 360 px the milestone wraps under the name. The owner stays beside it, and all three rows fit without sideways scrolling.",
      ),
      turn(
        "9:54 AM",
        "Report back to Atlas.",
        "Sent Atlas the narrow-screen result and the empty-workspace check. The directory layout is ready for the walkthrough.",
      ),
    ],
    messages: [
      {
        user: true,
        time: "9:43 AM",
        text: "Atlas asked us to review the directory layout. What belongs on each project row?",
      },
      {
        time: "9:43 AM",
        text: "Please include the empty workspace and a phone-width row in your review.",
        sender: "Atlas",
      },
      {
        time: "9:44 AM",
        text: "Name, owner and next milestone. The [review notes](notes/directory-review.md) include the desktop and empty states.",
        mark: "Bookmarks",
      },
      {
        time: "9:47 AM",
        text: "The layout is live at [localhost:5173/projects](http://localhost:5173/projects). Should we keep the owner visible on narrower screens?",
        mark: "Todo",
      },
    ],
  },
  {
    title: "Keyboard navigation",
    kind: "Topic",
    turns: [
      turn(
        "9:52 AM",
        "Test a filtered list.",
        "With only Mobile app visible, Enter opened its detail and Escape returned focus to Mobile app. The filter stayed in place.",
      ),
      turn(
        "9:54 AM",
        "Send Atlas the results.",
        "Atlas has the keyboard checklist with passing results for the first, last and filtered rows.",
      ),
    ],
    messages: [
      {
        user: true,
        time: "9:45 AM",
        text: "Check that I can open a project and get back to the list without using a mouse.",
      },
      {
        time: "9:46 AM",
        text: "Please check the first and last project. I need the return path for Friday’s walkthrough.",
        sender: "Atlas",
      },
      {
        time: "9:47 AM",
        text: "The first row regained focus. I’m repeating the check from the bottom of the list.",
      },
      {
        time: "9:48 AM",
        text: "Enter opens the selected project. Escape takes you back to the same row. I saved the steps in [keyboard-check.md](notes/keyboard-check.md).",
        mark: "Bookmarks",
      },
    ],
  },
];
const atlas: Bot = {
  title: "Atlas",
  kind: "Bot",
  topics,
  color: "#458588",
  turns: [
    turn(
      "9:52 AM",
      "Hide archived projects.",
      "The default view now shows three active projects. I asked Clover to check the release dates against the owner sign-offs.",
    ),
    turn(
      "9:54 AM",
      "Share the walkthrough.",
      "Clover confirmed Friday is the internal beta. I sent the preview and keyboard checklist to the three project owners for Friday’s walkthrough.",
    ),
  ],
  messages: [
    {
      user: true,
      time: "9:41 AM",
      text: "Can you get the project directory ready for Friday’s walkthrough?",
    },
    {
      time: "9:42 AM",
      text: "I asked #Directory layout to check the rows and #Keyboard navigation to test focus. The directory is ready for a first look.",
      workflow: true,
    },
    {
      time: "9:48 AM",
      text: "Open [localhost:5173/projects](http://localhost:5173/projects) to try it. The [review notes](notes/directory-review.md) cover what changed.",
      mark: "Bookmarks",
    },
    {
      time: "9:49 AM",
      text: "Should archived projects stay hidden for the walkthrough?",
      mark: "Todo",
    },
  ],
};
export const bots: Bot[] = [
  atlas,
  {
    title: "Clover",
    kind: "Bot",
    color: "#689d6a",
    topics: [],
    turns: [
      turn(
        "9:52 AM",
        "Confirm the beta dates.",
        "Noah confirmed the mobile build goes to staff Friday and customers Monday. Atlas asked which date belongs in the walkthrough.",
      ),
      turn(
        "9:54 AM",
        "Send Atlas the sign-off.",
        "Sent Atlas the Friday milestone with Noah’s approval. The public release checklist still points to Monday.",
      ),
    ],
    messages: [
      { user: true, time: "9:50 AM", text: "Who still needs to sign off on the walkthrough?" },
      {
        time: "9:50 AM",
        text: "Can you get me the signed-off milestone for Mobile app? The walkthrough still has a provisional date.",
        sender: "Atlas",
      },
      {
        time: "9:50 AM",
        text: "I have the desktop approval. The mobile release checklist lists two dates.",
      },
      {
        time: "9:51 AM",
        text: "Maya approved the design system. Should I ask Noah to confirm the mobile milestone before Friday?",
        mark: "Todo",
      },
    ],
  },
];

export function conversationBot(thread: Conversation) {
  if (thread.kind === "Bot") return thread;
  if (thread.kind === "Topic") return bots.find((bot) => bot.topics.includes(thread));
}

export const sessions: Session[] = [
  {
    title: "Build the directory",
    client: "codex",
    workspace: "directory",
    status: "Completed",
    kind: "Session",
    turns: [
      turn(
        "9:52 AM",
        "Try an empty workspace.",
        "With zero projects the list shows Create project. Adding the first project replaces that prompt with its row.",
      ),
      turn(
        "9:54 AM",
        "Run the row tests.",
        "All four fixtures passed: empty, first project, missing milestone and long owner name. The directory build is ready for review.",
      ),
    ],
    messages: [
      { user: true, time: "9:42 AM", text: "Build the project rows from the directory review." },
      {
        time: "9:43 AM",
        text: "I’m using the design system, mobile app and developer portal as fixtures for the populated list.",
      },
      {
        time: "9:46 AM",
        text: "The rows now show the owner and next milestone. I kept the empty workspace state separate.",
      },
      {
        time: "9:47 AM",
        text: "The dev server is ready at [localhost:5173/projects](http://localhost:5173/projects). I checked the result against the [review notes](notes/directory-review.md).",
      },
    ],
  },
  {
    title: "Check focus restoration",
    client: "claude-code",
    workspace: "directory",
    status: "Completed",
    kind: "Session",
    turns: [
      turn(
        "9:52 AM",
        "Reorder the open row.",
        "I moved the open project from first to last. Escape restored focus to the same project ID at its new position.",
      ),
      turn(
        "9:54 AM",
        "Test a removed row.",
        "When the open project disappeared, focus landed on the search field. Both reorder and removal now pass the regression tests.",
      ),
    ],
    messages: [
      { user: true, time: "9:45 AM", text: "Trace focus when a project closes." },
      {
        time: "9:46 AM",
        text: "Closing the detail remounts the list. The old DOM reference points at a detached row.",
      },
      {
        time: "9:47 AM",
        text: "I saved the project ID before opening detail and look up the matching row after the list renders.",
      },
      {
        time: "9:48 AM",
        text: "The list now restores focus by project ID. Both the first and last rows pass the [keyboard check](notes/keyboard-check.md).",
      },
    ],
  },
  {
    title: "Audit color contrast",
    kind: "Session",
    client: "codex",
    workspace: "design-system",
    status: "Working",
    turns: [
      turn(
        "9:52 AM",
        "Measure archived badges.",
        "Archived badge text measured 3.8:1 on its gray background. A darker text token raises it to 5.2:1.",
      ),
      turn(
        "9:54 AM",
        "Apply the darker token.",
        "Updated the archived badge and reran the palette check. Every milestone label now clears 4.5:1 in both themes.",
      ),
    ],
    messages: [
      { user: true, time: "9:46 AM", text: "Check the milestone badges against the new palette." },
      {
        time: "9:47 AM",
        text: "I sampled the rendered text and background for each badge in the light and dark themes.",
      },
      {
        time: "9:48 AM",
        text: "The archived state uses a separate gray token, so it needs its own measurement.",
      },
      {
        time: "9:50 AM",
        text: "The active badges pass. I’m checking the muted colors on archived rows now.",
      },
    ],
  },
  {
    title: "Confirm the beta date",
    kind: "Session",
    client: "claude-code",
    workspace: "mobile-app",
    status: "Waiting for input",
    turns: [
      turn(
        "9:52 AM",
        "Use Friday internally.",
        "The checklist now separates Friday’s staff build from Monday’s public rollout. Noah is listed as the release owner.",
      ),
      turn(
        "9:54 AM",
        "Notify Clover.",
        "Clover received both dates and Noah’s sign-off. The walkthrough can use Friday without announcing the public launch early.",
      ),
    ],
    messages: [
      { user: true, time: "9:46 AM", text: "Update the release checklist for the mobile beta." },
      {
        time: "9:47 AM",
        text: "The release calendar lists a staff build and a public rollout under the same beta milestone.",
      },
      {
        time: "9:48 AM",
        text: "Noah owns both entries. The release checklist currently has a single undated item.",
      },
      {
        time: "9:50 AM",
        text: "The build is ready. Should the checklist use Friday’s internal date or Monday’s public launch?",
      },
    ],
  },
  {
    title: "Refresh the API example",
    kind: "Session",
    client: "codex",
    workspace: "developer-portal",
    status: "Completed",
    turns: [
      turn(
        "9:52 AM",
        "Try a missing milestone.",
        "The sample printed null for a project without a milestone. I added a “No milestone yet” label to the quickstart output.",
      ),
      turn(
        "9:54 AM",
        "Verify both examples.",
        "Ran the quickstart against both sample responses. The dated milestone and the empty label match the published examples.",
      ),
    ],
    messages: [
      {
        user: true,
        time: "9:46 AM",
        text: "Bring the quickstart in line with the projects endpoint.",
      },
      {
        time: "9:47 AM",
        text: "The old example reads milestone as a string. The endpoint now returns a milestone object or null.",
      },
      {
        time: "9:48 AM",
        text: "I switched the example to read the milestone title and used the owner from the same response.",
      },
      {
        time: "9:50 AM",
        text: "The example now returns the owner and next milestone. I ran it against the sample project.",
      },
    ],
  },
];

export function savedMessages(conversation: Conversation, mark: NonNullable<Message["mark"]>) {
  const scope =
    conversation.kind === "Bot" ? [conversation, ...conversation.topics] : [conversation];
  return scope.flatMap((thread) =>
    thread.messages
      .filter((message) => message.mark === mark)
      .map((message) => ({ thread, message })),
  );
}

type DemoDiffLine = {
  number: number;
  mark: " " | "+" | "-";
  tokens: { text: string; tone?: "tag" | "word" }[];
};

const projectDiff: DemoDiffLine[] = [
  {
    number: 18,
    mark: " ",
    tokens: [{ text: "  " }, { text: "<", tone: "tag" }, { text: "ProjectRow" }],
  },
  {
    number: 19,
    mark: "-",
    tokens: [{ text: "    tabindex={" }, { text: "-1", tone: "word" }, { text: "}" }],
  },
  {
    number: 19,
    mark: "+",
    tokens: [{ text: "    tabindex={" }, { text: "0", tone: "word" }, { text: "}" }],
  },
  { number: 20, mark: " ", tokens: [{ text: "  " }, { text: "/>", tone: "tag" }] },
];

const reviewDiff: DemoDiffLine[] = files["notes/directory-review.md"]
  .split("\n")
  .map((text, i) => ({
    number: i + 1,
    mark: "+",
    tokens: [{ text }],
  }));

export const gitChanges = [
  {
    status: "M",
    name: "ProjectList.svelte",
    dir: "src",
    header: "@@ -18,3 +18,3 @@",
    rows: projectDiff,
  },
  {
    status: "A",
    name: "directory-review.md",
    dir: "notes",
    header: `@@ -0,0 +1,${reviewDiff.length} @@`,
    rows: reviewDiff,
  },
].map((file) => ({
  ...file,
  additions: file.rows.filter((row) => row.mark === "+").length,
  deletions: file.rows.filter((row) => row.mark === "-").length,
}));
