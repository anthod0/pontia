import { isPdf, officeFormat } from "../../components/chat/fileKind";
import { readOfficePreview, type OfficePreview } from "$lib/downloads/officePreview";
import type { DirectoryListing } from "../../api/sessionFiles";
import { onDestroy, tick } from "svelte";
import { fromStore } from "svelte/store";
import { translate } from "$lib/i18n";
import { highlightMarkdownCode } from "$lib/components/ai-elements/message/markdownHighlighter";
import {
  usesPreviewFrame,
  readTextPreview,
  textFileLanguage,
  TextPreviewError,
} from "$lib/downloads/textPreview";
import { downloads, downloadKey } from "$lib/downloads/manager";
import { mediaType, readPreviewBlob } from "$lib/downloads/preview";
import { copyText } from "$lib/copyText";
import { ApiError } from "../../api/errors";
import {
  provideFilePreviewNavigator,
  type FilePreviewTarget,
} from "../../components/chat/filePreviewContext";
import { toast } from "svelte-sonner";
/** One file in the panel's navigation history, with the reading position to restore on return. */
type HistoryEntry = Pick<FilePreviewTarget, "path" | "anchor" | "inspection" | "parents"> & {
  view: string;
  scrollTop: number;
};

function historyEntry({ path, anchor, inspection, parents }: FilePreviewTarget): HistoryEntry {
  return { path, anchor, inspection, parents, view: "preview", scrollTop: 0 };
}
type PreviewFailure =
  | { kind: "missing" | "officeFailed" | "officeTooLarge" | "tooLarge" | "notText" }
  | { kind: "failed"; message: string };

export function createFilePreview(
  target: FilePreviewTarget,
  openFile?: (next: FilePreviewTarget) => void,
  onselect?: (next: FilePreviewTarget) => void,
) {
  const tasks = fromStore(downloads);
  // The panel is recreated for each target opened from outside, so history starts from the initial target.
  let history = $state.raw<HistoryEntry[]>([historyEntry(target)]);
  const current = $derived(history[history.length - 1]);
  const path = $derived(current.path);
  const name = $derived(path.slice(path.lastIndexOf("/") + 1) || "/");
  // A remounted desktop panel starts a new history at the visible path.
  const breadcrumbs = $derived.by(() => {
    const trail = [...(current.parents ?? []), path];
    return openFile ? trail : trail.slice(-history.length);
  });
  let directory = $state.raw<DirectoryListing | null>(null);
  const language = $derived(textFileLanguage(path));
  const framePreview = $derived(usesPreviewFrame(name));
  const delimiter = $derived(/\.csv$/i.test(name) ? "," : /\.tsv$/i.test(name) ? "\t" : null);
  const treeFormat = $derived(
    name.includes(".") && (language === "json" || language === "yaml") ? language : null,
  );
  const hasPreview = $derived(
    language === "markdown" || framePreview || delimiter !== null || treeFormat !== null,
  );
  const key = $derived(downloadKey(target.device.id, target.sessionId, { path }));
  const task = $derived(tasks.current.find((task) => task.key === key));
  const receiving = $derived(task?.status === "receiving");
  let pdf = $state.raw<Blob | null>(null);
  let office = $state.raw<OfficePreview>(null);
  let media = $state(false);
  let text = $state<string | null>(null);
  let failure = $state<PreviewFailure | null>(null);
  let copied = $state(false);
  let copyTimer: ReturnType<typeof setTimeout> | undefined;
  let view = $state("preview");
  let panel: HTMLElement;
  const highlighted = $derived(
    text === null || (hasPreview && view === "preview")
      ? ""
      : highlightMarkdownCode(text, language),
  );

  provideFilePreviewNavigator({
    open(next) {
      if (next.device !== target.device || next.sessionId !== target.sessionId) return;
      if (next.path === path) {
        if (next.anchor) void scrollToAnchor(next.anchor);
        return;
      }
      if (openFile) {
        openFile(next);
        return;
      }
      history = [
        ...history.slice(0, -1),
        { ...current, view, scrollTop: scroller()?.scrollTop ?? 0 },
        historyEntry(next),
      ];
      onselect?.(next);
    },
  });

  $effect(() => {
    const { device, sessionId } = target;
    const entry = current;
    const controller = new AbortController();
    directory = null;
    pdf = null;
    office = null;
    media = false;
    text = null;
    failure = null;
    copied = false;
    view = entry.anchor ? "preview" : entry.view;
    async function load() {
      const inspection =
        entry.inspection ??
        (await device.fileApi.inspectPath(sessionId, entry.path, controller.signal));
      if (controller.signal.aborted) return;
      if (inspection.kind === "directory") directory = inspection;
      else if (mediaType(entry.path)) media = true;
      else {
        const response = await device.fileApi.pathFileContent(
          sessionId,
          entry.path,
          controller.signal,
        );
        const format = officeFormat(entry.path);
        if (format) {
          const result = await readOfficePreview(response, format, controller.signal);
          if (controller.signal.aborted) return;
          if (!result) failure = { kind: "officeTooLarge" };
          office = result;
        } else if (isPdf(entry.path)) {
          const blob = await readPreviewBlob(response, "application/pdf");
          if (controller.signal.aborted) return;
          if (!blob) failure = { kind: "officeTooLarge" };
          pdf = blob;
        } else {
          const content = await readTextPreview(response, entry.path);
          if (controller.signal.aborted) return;
          text = content;
        }
      }
      await tick();
      if (controller.signal.aborted) return;
      if (entry.anchor) await scrollToAnchor(entry.anchor);
      else if (entry.scrollTop) scroller()?.scrollTo({ top: entry.scrollTop });
    }
    void load().catch((cause) => {
      if (!controller.signal.aborted) failure = previewFailure(cause);
    });
    return () => controller.abort();
  });

  onDestroy(() => clearTimeout(copyTimer));

  function scroller() {
    return panel.querySelector<HTMLElement>("[data-file-preview-content]:not([hidden])");
  }

  async function scrollToAnchor(anchor: string) {
    if (language !== "markdown") return;
    view = "preview";
    await tick();
    const heading = [...(scroller()?.querySelectorAll("[id]") ?? [])].find(
      (element) => element.id === anchor,
    );
    heading?.scrollIntoView({ block: "start" });
  }

  function goBack(steps: number) {
    if (openFile) {
      window.history.go(-steps);
      return;
    }
    history = history.slice(0, -steps);
    onselect?.({ device: target.device, sessionId: target.sessionId, ...current });
  }

  function refresh() {
    const content = scroller();
    history = [
      ...history.slice(0, -1),
      {
        ...current,
        inspection: current.inspection?.kind === "file" ? current.inspection : undefined,
        anchor: null,
        view,
        scrollTop: content?.scrollTop ?? 0,
      },
    ];
  }

  async function copy() {
    if (text === null) return;
    copied = await copyText(text);
    clearTimeout(copyTimer);
    if (copied)
      copyTimer = setTimeout(() => {
        copied = false;
      }, 1600);
    else toast.error(translate("files.copyFailed"), { duration: 6000 });
  }

  function download() {
    downloads.start(target.device.id, target.sessionId, { path }, name);
  }

  function previewFailure(cause: unknown): PreviewFailure {
    if (cause instanceof ApiError && cause.status === 404) return { kind: "missing" };
    if (officeFormat(path)) return { kind: "officeFailed" };
    if (cause instanceof TextPreviewError) return { kind: cause.reason };
    return { kind: "failed", message: cause instanceof Error ? cause.message : String(cause) };
  }
  return {
    refresh,
    copy,
    download,
    back: () => goBack(1),
    goBack,
    get directory() {
      return directory;
    },
    get breadcrumbs() {
      return breadcrumbs;
    },
    get pdf() {
      return pdf;
    },
    get office() {
      return office;
    },
    get media() {
      return media;
    },
    get showActions() {
      return (
        media ||
        pdf !== null ||
        office !== null ||
        text !== null ||
        current.inspection?.kind === "file"
      );
    },
    get canGoBack() {
      return history.length > 1;
    },
    set panel(node: HTMLElement) {
      panel = node;
    },
    get panel() {
      return panel;
    },
    get view() {
      return view;
    },
    set view(next: string) {
      view = next;
    },
    get text() {
      return text;
    },
    get failure() {
      return failure;
    },
    get name() {
      return name;
    },
    get highlighted() {
      return highlighted;
    },
    get receiving() {
      return receiving;
    },
    get task() {
      return task;
    },
    get path() {
      return path;
    },
    get treeFormat() {
      return treeFormat;
    },
    get framePreview() {
      return framePreview;
    },
    get delimiter() {
      return delimiter;
    },
    get hasPreview() {
      return hasPreview;
    },
    get copied() {
      return copied;
    },
  };
}
