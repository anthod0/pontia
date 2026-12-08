export type Panel = "Files" | "Preview" | "Context" | "Search" | "Messages" | "Workflows" | "Git";
export type Message = {
  user?: boolean;
  time: string;
  text: string;
  workflow?: boolean;
  mark?: "Todo" | "Bookmarks";
};
export type Conversation = {
  title: string;
  kind: "Bot" | "Topic" | "Session";
  messages: Message[];
};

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
export const bot: Conversation = {
  title: "Atlas",
  kind: "Bot",
  messages: [
    {
      user: true,
      time: "9:41 AM",
      text: "Can you get the project directory ready for Friday’s walkthrough?",
    },
    {
      time: "9:42 AM",
      text: "I’ve put the layout and keyboard checks into one workflow. The directory is ready for a first look.",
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
export const topics: Conversation[] = [
  {
    title: "Directory layout",
    kind: "Topic",
    messages: [
      {
        user: true,
        time: "9:43 AM",
        text: "Let’s keep the directory easy to scan. What belongs on each project row?",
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
    messages: [
      {
        user: true,
        time: "9:45 AM",
        text: "Check that I can open a project and get back to the list without using a mouse.",
      },
      {
        time: "9:48 AM",
        text: "Enter opens the selected project. Escape takes you back to the same row. I saved the steps in [keyboard-check.md](notes/keyboard-check.md).",
        mark: "Bookmarks",
      },
    ],
  },
];
export const sessions: Conversation[] = [
  {
    title: "Build the directory",
    kind: "Session",
    messages: [
      { user: true, time: "9:42 AM", text: "Build the project rows from the directory review." },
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
    kind: "Session",
    messages: [
      { user: true, time: "9:45 AM", text: "Trace focus when a project closes." },
      {
        time: "9:48 AM",
        text: "The list now restores focus by project ID. Both the first and last rows pass the [keyboard check](notes/keyboard-check.md).",
      },
    ],
  },
];

export function savedMessages(conversation: Conversation, mark: NonNullable<Message["mark"]>) {
  const scope = conversation === bot ? [bot, ...topics] : [conversation];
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
