import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { ChevronDown, Download, FileAudio, LoaderCircle, MessageCircle, Mic, Settings } from "lucide-react";
import { Wordmark } from "@/components/brand";
import { toast } from "sonner";
import { api, MAX_TAKE_SECONDS, message, type Compute, type Family, type Listed, type Progress, type Status } from "@/lib/api";
import { AppUpdate } from "@/components/app-update";
import { Composer } from "@/components/composer";
import { ContributeView } from "@/components/contribute";
import { EntryView, type Entry } from "@/components/entry";
import { DownloadModelDialog, mb, ModelSetup, modelName } from "@/components/model-setup";
import { SettingsDialog } from "@/components/settings-dialog";
import { TalkView } from "@/components/talk";
import { ThemeMenu } from "@/components/theme-menu";
import { badgeVariants } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Progress as Bar } from "@/components/ui/progress";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { cn, ICON } from "@/lib/utils";
import { WindowControls, windows } from "@/components/window-controls";

const SAVED = "3yiddish.entries";
/** The Mac's window buttons take the top row's start, so the logo goes under them. */
const mac = navigator.userAgent.includes("Mac");
/** Waveform history kept while recording: more than the widest composer shows. */
const BARS = 320;

function loadEntries(): Entry[] {
  try {
    const saved: Entry[] = JSON.parse(localStorage.getItem(SAVED) ?? "[]");
    // A transcription cut off by closing the app is offered again.
    return saved.map((e) =>
      e.state === "transcribing" ? { ...e, state: "error", error: "Interrupted." } : e,
    );
  } catch {
    return [];
  }
}

/**
 * What gives way in the top row when the window is too narrow for all of it, first to go
 * first. The logo and the window buttons always stay.
 */
const GIVE_WAY = ["contribute", "talk", "compute", "settings", "theme", "model"];

/** Show everything that fits in the row; hide the rest, in GIVE_WAY's order. */
function fit(row: HTMLElement) {
  const items = GIVE_WAY.map((key) => row.querySelector<HTMLElement>(`[data-give-way="${key}"]`));
  for (const el of items) if (el) el.style.display = "";
  for (const el of items) {
    if (row.scrollWidth <= row.clientWidth) break;
    if (el) el.style.display = "none";
  }
}

/** Space starts a take unless the person is typing somewhere, or a dialog or menu is open. */
function typing(target: EventTarget | null) {
  const el = target as HTMLElement | null;
  if (document.querySelector('[role="dialog"], [role="menu"]')) return true;
  return !!el && (el.isContentEditable || ["INPUT", "TEXTAREA", "SELECT"].includes(el.tagName));
}

export default function App() {
  const [status, setStatus] = useState<Status | null>(null);
  const [entries, setEntries] = useState<Entry[]>(loadEntries);
  const [recording, setRecording] = useState(false);
  const [levels, setLevels] = useState<number[]>(() => Array(BARS).fill(0));
  const [seconds, setSeconds] = useState(0);
  const [pulling, setPulling] = useState(false);
  const [progress, setProgress] = useState<Progress | null>(null);
  const [pullError, setPullError] = useState<string | null>(null);
  /** A newer version of a model on this computer is out. */
  const [newer, setNewer] = useState(false);
  /** Every model the menu offers: on disk, or published and not downloaded yet. */
  const [catalog, setCatalog] = useState<Listed[]>([]);
  /** The model whose download is being asked about, and the one downloading now. */
  const [asking, setAsking] = useState<Listed | null>(null);
  const [downloading, setDownloading] = useState<string | null>(null);
  const [dragging, setDragging] = useState(false);
  const [shortcut, setShortcut] = useState<string | null>(null);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [checking, setChecking] = useState(false);
  /** The take going now came from the push-to-talk shortcut. */
  const [ptt, setPtt] = useState(false);
  /** Transcribe (the chat), Contribute (record takes to test the model) or Chat (talk to it). */
  const [view, setView] = useState<"chat" | "contribute" | "talk">("chat");
  /** Chat runs on this computer (not on an Intel Mac). */
  const [talkable, setTalkable] = useState(false);
  /** The Contribute switch in Settings: off until switched on. */
  const [contributing, setContributing] = useState(false);
  const [owner, setOwner] = useState(false);
  const [sharing, setSharing] = useState(false);
  /** The chat's scroller, and the composer floating over its bottom. */
  const scroller = useRef<HTMLElement>(null);
  /** The header's top row: what does not fit there gives way (see GIVE_WAY). */
  const topRow = useRef<HTMLDivElement>(null);
  const floating = useRef<HTMLElement>(null);
  /** How tall the floating composer is: the chat leaves that much room under the last message. */
  const [under, setUnder] = useState(0);
  /** The chat's scrollbar width: the composer leaves it free too, so both line up exactly. */
  const [gutter, setGutter] = useState(0);
  const queue = useRef<Promise<unknown>>(Promise.resolve());
  const busy = useRef(false); // a start/stop is on its way

  const ready = !!status?.model;

  const refresh = useCallback(async () => {
    const s = await api.status();
    setStatus(s);
    return s;
  }, []);

  useEffect(() => {
    refresh().then((s) => {
      if (s.model) api.warm().catch((e) => toast.error(message(e)));
      api.newerModel().then((v) => setNewer(!!s.model && v));
      api.modelCatalog().then(setCatalog);
    });
    const off = api.onModelProgress(setProgress);
    return () => void off.then((f) => f());
  }, [refresh]);

  useEffect(() => {
    api.chatState().then((s) => setTalkable(s.available)).catch(() => {});
  }, []);

  useEffect(() => {
    api.shortcutGet().then((info) => {
      setShortcut(info.shortcut);
      if (info.error) toast.error(info.error);
    });
    const off = api.onPtt((e) => {
      switch (e.state) {
        case "recording":
          setLevels(Array(BARS).fill(0));
          setSeconds(0);
          setPtt(true);
          setRecording(true);
          break;
        case "cancelled":
          setPtt(false);
          setRecording(false);
          if (e.reason && document.visibilityState === "visible") toast(e.reason);
          break;
        case "transcribing":
          setPtt(false);
          setRecording(false);
          setEntries((all) => [...all, { clip: e.clip, recorded: true, at: Date.now(), state: "transcribing" }]);
          break;
        case "done":
          update(e.id, { state: "done", text: e.transcript.text, ms: e.transcript.ms, compute: e.transcript.compute });
          break;
        case "error":
          update(e.id, { state: "error", error: e.error });
          break;
      }
    });
    return () => void off.then((f) => f());
  }, []);

  // Contributing is off unless switched on in Settings; nothing about it is ever asked. (Sharing
  // switched on in an earlier version, or in the terminal app, counts as on.)
  useEffect(() => {
    api
      .contributeState()
      .then((s) => {
        setOwner(s.owner);
        setContributing(s.owner || s.accepted || s.sharing);
        setSharing(s.sharing);
      })
      .catch(() => {});
  }, []);

  /** A chat transcription into Contribute: a new take with its recording and text, opened to review. */
  async function contributeEntry(entry: Entry) {
    if (recording) return;
    try {
      await api.takeFrom(entry.clip.path, entry.text ?? "", entry.compute);
      setView("contribute");
    } catch (e) {
      toast.error(message(e));
    }
  }

  async function setContribute(on: boolean) {
    try {
      const s = await api.contributeSet(on);
      setContributing(on && (s.accepted || s.sharing));
      setSharing(s.sharing);
    } catch (e) {
      toast.error(`Cannot save the setting: ${message(e)}`);
    }
  }

  useEffect(() => {
    try {
      localStorage.setItem(SAVED, JSON.stringify(entries.slice(-200)));
    } catch {
      /* storage full or unavailable: history just is not kept */
    }
  }, [entries]);

  useEffect(() => {
    const el = scroller.current;
    el?.scrollTo({ top: el.scrollHeight, behavior: "smooth" });
  }, [entries.length, recording]);

  // The top row refits when the window resizes, and after every render (buttons come and go).
  useLayoutEffect(() => {
    if (topRow.current) fit(topRow.current);
  });
  useEffect(() => {
    const row = topRow.current;
    if (!row) return;
    const watch = new ResizeObserver(() => fit(row));
    watch.observe(row);
    return () => watch.disconnect();
  }, []);

  useEffect(() => {
    const el = floating.current;
    const chat = scroller.current;
    if (!el) return;
    const measure = () => {
      setUnder(el.offsetHeight);
      setGutter(chat ? chat.offsetWidth - chat.clientWidth : 0);
    };
    const watch = new ResizeObserver(measure);
    watch.observe(el);
    if (chat) {
      watch.observe(chat);
      // The scrollbar comes and goes with the content, which resizes the column inside.
      if (chat.firstElementChild) watch.observe(chat.firstElementChild);
    }
    return () => watch.disconnect();
  }, [view, ready]);

  const update = (id: string, patch: Partial<Entry>) =>
    setEntries((all) => all.map((e) => (e.clip.id === id ? { ...e, ...patch } : e)));

  /** Transcribe in order, one at a time (the engine does one at a time anyway). */
  /** `model`: transcribe with this installed model (Transcribe again's menu); else the active one. */
  const transcribe = useCallback((entry: Entry, model?: string) => {
    update(entry.clip.id, { state: "transcribing", error: undefined });
    queue.current = queue.current.then(async () => {
      try {
        const t = await api.transcribe(entry.clip.path, entry.recorded, model);
        update(entry.clip.id, {
          state: "done",
          text: t.text,
          ms: t.ms,
          compute: t.compute,
          model: t.model ?? undefined,
        });
        // The header's CPU/GPU follows the active model, not one used just this once.
        if (!model) setStatus((s) => (s ? { ...s, compute: t.compute } : s));
      } catch (e) {
        update(entry.clip.id, { state: "error", error: message(e) });
      }
    });
  }, []);

  const add = useCallback(
    (clip: Entry["clip"], recorded: boolean) => {
      const entry: Entry = { clip, recorded, at: Date.now(), state: "transcribing" };
      setEntries((all) => [...all, entry]);
      transcribe(entry);
    },
    [transcribe],
  );

  // ---- Recording ----
  const start = useCallback(async () => {
    if (busy.current || recording || !ready) return;
    busy.current = true;
    try {
      await api.recordStart();
      setLevels(Array(BARS).fill(0));
      setSeconds(0);
      setRecording(true);
    } catch (e) {
      toast.error(message(e));
    } finally {
      busy.current = false;
    }
  }, [recording, ready]);

  const stop = useCallback(async () => {
    if (busy.current || !recording) return;
    busy.current = true;
    setRecording(false);
    setPtt(false);
    try {
      add(await api.recordStop(), true);
    } catch (e) {
      toast(message(e));
    } finally {
      busy.current = false;
    }
  }, [recording, add]);

  const cancel = useCallback(() => {
    if (!recording) return;
    setRecording(false);
    setPtt(false);
    void api.recordCancel();
  }, [recording]);

  useEffect(() => {
    if (!recording) return;
    const timer = setInterval(async () => {
      const l = await api.recordLevel();
      if (l.failed) {
        toast.error(l.failed);
        cancel();
        return;
      }
      setSeconds(l.seconds);
      setLevels((prev) => [...prev.slice(1), l.level]);
      if (l.seconds >= MAX_TAKE_SECONDS) {
        clearInterval(timer);
        void stop();
      }
    }, 60);
    return () => clearInterval(timer);
  }, [recording, cancel, stop]);

  // Hold Space to talk; Esc cancels. (Contribute has its own keys.)
  useEffect(() => {
    if (view !== "chat") return;
    const down = (e: KeyboardEvent) => {
      if ((e.code === "Space" || e.key === " ") && !e.repeat && !typing(e.target)) {
        e.preventDefault();
        void start();
      } else if (e.code === "Escape") cancel();
    };
    const up = (e: KeyboardEvent) => {
      if ((e.code === "Space" || e.key === " ") && !typing(e.target)) {
        e.preventDefault();
        void stop();
      }
    };
    window.addEventListener("keydown", down);
    window.addEventListener("keyup", up);
    return () => {
      window.removeEventListener("keydown", down);
      window.removeEventListener("keyup", up);
    };
  }, [start, stop, cancel, view]);

  // ---- Files: drag and drop, + button, paste ----
  const importFiles = useCallback(
    async (files: File[]) => {
      for (const file of files) {
        try {
          add(await api.importFile(file), false);
        } catch (e) {
          toast.error(`${file.name}: ${message(e)}`);
        }
      }
    },
    [add],
  );

  useEffect(() => {
    const off = getCurrentWebview().onDragDropEvent(async (e) => {
      if (view !== "chat") return;
      if (e.payload.type === "enter" || e.payload.type === "over") setDragging(true);
      else if (e.payload.type === "leave") setDragging(false);
      else if (e.payload.type === "drop") {
        setDragging(false);
        if (!ready) return;
        for (const path of e.payload.paths) {
          try {
            add(await api.importPath(path), false);
          } catch (err) {
            toast.error(`${path.split(/[\\/]/).pop()}: ${message(err)}`);
          }
        }
      }
    });
    return () => void off.then((f) => f());
  }, [add, ready, view]);

  useEffect(() => {
    const paste = (e: ClipboardEvent) => {
      const files = Array.from(e.clipboardData?.files ?? []);
      if (files.length && ready && view === "chat") {
        e.preventDefault();
        void importFiles(files);
      }
    };
    window.addEventListener("paste", paste);
    return () => window.removeEventListener("paste", paste);
  }, [importFiles, ready, view]);

  // ---- Model ----
  async function pull() {
    setPulling(true);
    setPullError(null);
    setProgress(null);
    try {
      const version = await api.pullModel();
      setNewer(false);
      await refresh();
      api.modelCatalog().then(setCatalog);
      toast.success(`Speech model ${version} is ready`);
      api.warm().catch((e) => toast.error(message(e)));
    } catch (e) {
      setPullError(message(e));
      if (ready) toast.error(message(e));
    } finally {
      setPulling(false);
    }
  }

  /** The newer version of the model in use: the catalog's model of the same kind, not here yet. */
  function newerOf(list: Listed[]) {
    return list.find((m) => !m.installed && (m.label === "Omnilingual") === !!status?.cpuOnly) ?? null;
  }

  /** Ask before downloading the newer model, saying which one and how big; without its details
      (the catalog could not be read), download the newer versions as before. */
  function offerNewer(list: Listed[]) {
    const m = newerOf(list);
    if (m) setAsking(m);
    else return pull();
  }

  /** The model tag: offer the newer model when there is one, else look for one. */
  async function checkForUpdates() {
    if (pulling || checking) return;
    if (newer) return offerNewer(catalog);
    setChecking(true);
    try {
      const v = await api.newerModel();
      const list = await api.modelCatalog();
      setCatalog(list);
      if (v) {
        setNewer(true);
        await offerNewer(list);
      } else toast.success("You have the latest speech model.");
    } catch (e) {
      toast.error(`Cannot check for a newer model: ${message(e)}`);
    } finally {
      setChecking(false);
    }
  }

  /** Settings: roll one kind of model back to its older version, which becomes the one in use. */
  async function rollback(family: Family) {
    if (!family.older || recording) return;
    try {
      await api.rollbackModel(family.older);
      await refresh();
      api.modelCatalog().then(setCatalog);
      api.newerModel().then(setNewer);
      toast.success(`Now using ${modelName(family.label)}, version ${family.older}.`);
      api.warm().catch((e) => toast.error(message(e)));
    } catch (e) {
      toast.error(message(e));
    }
  }

  /** The model tag's menu: make another installed model the active one. */
  async function switchModel(version: string) {
    if (!version || version === status?.model || recording) return;
    try {
      const label = await api.switchModel(version);
      await refresh();
      api.newerModel().then(setNewer);
      toast(`Now using ${modelName(label)}.`);
      api.warm().catch((e) => toast.error(message(e)));
    } catch (e) {
      toast.error(message(e));
    }
  }

  /** A model from the menu that is not here yet, after its download was agreed to. */
  async function download(model: Listed) {
    setAsking(null);
    if (pulling || recording) return;
    setPulling(true);
    setDownloading(model.label);
    setProgress(null);
    try {
      await api.downloadModel(model.version);
      if (model.version === newerOf(catalog)?.version) setNewer(false);
      await refresh();
      api.newerModel().then(setNewer);
      api.modelCatalog().then(setCatalog);
      toast.success(`Now using ${modelName(model.label)}.`);
      api.warm().catch((e) => toast.error(message(e)));
    } catch (e) {
      toast.error(message(e));
    } finally {
      setPulling(false);
      setDownloading(null);
    }
  }

  async function setCompute(mode: string) {
    if (!mode || mode === status?.compute) return;
    try {
      await api.setCompute(mode as Compute);
      setStatus((s) => (s ? { ...s, compute: mode as Compute } : s));
      toast(mode === "gpu" ? "Now running on the graphics card." : "Now running on the processor.");
      api.warm().catch((e) => toast.error(message(e)));
    } catch (e) {
      toast.error(message(e));
    }
  }

  function remove(entry: Entry) {
    setEntries((all) => all.filter((e) => e.clip.id !== entry.clip.id));
    void api.forgetAudio(entry.clip.path); // only the app's own copies are deleted
  }

  function clearHistory() {
    for (const e of entries) void api.forgetAudio(e.clip.path);
    setEntries([]);
  }

  /** The active model's name: its own label (a hand-placed model's), else its version. */
  const modelLabel = status?.models.find((m) => m.version === status.model)?.label ?? status?.model;
  /** The menu's models: the catalog (published ones, the main one first), then anything on disk
      it does not know of (offline, or put in by hand). */
  const menuModels: Listed[] = [
    ...catalog.map((m) => ({ ...m, installed: m.installed || !!status?.models.some((s) => s.version === m.version) })),
    ...(status?.models ?? [])
      .filter((s) => !catalog.some((m) => m.version === s.version))
      .map((s) => ({ ...s, size: 0, installed: true })),
  ];
  /** Why the GPU cannot be picked, said in the compute menu itself; null when it can. */
  const noGpu = !status
    ? null
    : status.cpuOnly
      ? `${modelLabel === "Omnilingual" ? "Our Omnilingual-based model" : "This model"} runs on the processor only. To use the graphics card, switch to the Whisper-based model in the model menu.`
      : !status.gpuAvailable
        ? "No usable graphics card on this computer."
        : null;

  // The logo and the model. On a Mac they get a row under the window buttons; elsewhere
  // (Windows, Linux) nothing else is up there, so they start the top row.
  const brand = (
    <>
      <button
        type="button"
        onClick={() => !recording && setView("chat")}
        className="rounded-sm outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50"
        aria-label="3Yiddish: back to Transcribe"
      >
        <Wordmark className="h-4" />
      </button>
      {/* The model tag opens a menu: the installed models to switch between (when there is more
          than one), and the check for a newer model. */}
      {status?.model && (
        <span data-give-way="model" className="flex">
        <DropdownMenu>
          <Tooltip>
            <TooltipTrigger asChild>
              <DropdownMenuTrigger asChild>
                <button
                  type="button"
                  disabled={pulling || checking}
                  aria-label={newer ? `Model ${modelLabel}: a newer model is available` : `Model ${modelLabel}`}
                  className={cn(
                    badgeVariants({ variant: "secondary" }),
                    "relative cursor-pointer gap-1 overflow-visible font-normal tabular-nums hover:bg-secondary/70 disabled:cursor-default",
                  )}
                >
                  {(pulling || checking) && <LoaderCircle className="animate-spin" />}
                  Model {modelLabel}
                  <ChevronDown className="size-3 opacity-60" />
                  {newer && !pulling && (
                    <span className="absolute -top-0.5 -right-0.5 size-2 rounded-full bg-red-500 ring-2 ring-background" />
                  )}
                </button>
              </DropdownMenuTrigger>
            </TooltipTrigger>
            <TooltipContent>
              {pulling
                ? downloading
                  ? `Downloading ${modelName(downloading)}…`
                  : "Downloading the new model…"
                : checking
                  ? "Looking for a newer model…"
                  : newer
                    ? "A newer speech model is out"
                    : "Speech model"}
            </TooltipContent>
          </Tooltip>
          <DropdownMenuContent align="start" className="w-auto min-w-44 whitespace-nowrap">
            {menuModels.length > 1 && (
              <>
                <DropdownMenuLabel className="text-xs font-normal text-muted-foreground">Speech model</DropdownMenuLabel>
                {/* A model here switches at once; one not downloaded yet asks first (DownloadModelDialog). */}
                <DropdownMenuRadioGroup value={status.model} onValueChange={switchModel}>
                  {menuModels.map((m) =>
                    m.installed ? (
                      <DropdownMenuRadioItem
                        key={m.version}
                        value={m.version}
                        disabled={recording}
                        // The model in use stands out from the rest, and from the hover.
                        className="data-[state=checked]:bg-primary/[0.07] data-[state=checked]:font-medium data-[state=checked]:focus:bg-primary/10"
                      >
                        {m.label}
                        {m.label !== m.version && (
                          <span className="ms-auto ps-3 text-xs font-normal text-muted-foreground tabular-nums">{m.version}</span>
                        )}
                      </DropdownMenuRadioItem>
                    ) : (
                      <DropdownMenuItem
                        key={m.version}
                        className="pe-8"
                        disabled={recording || pulling}
                        onSelect={() => setAsking(m)}
                      >
                        {m.label}
                        <span className="ms-auto ps-3 text-xs text-muted-foreground tabular-nums">{mb(m.size)}</span>
                        {/* A download button where the check mark goes; its edge darkens on hover. */}
                        <span
                          aria-hidden
                          className="absolute end-1 flex size-6 items-center justify-center rounded-md border bg-background shadow-xs transition-colors group-focus/dropdown-menu-item:border-foreground/40"
                        >
                          <Download className="size-3.5" />
                        </span>
                      </DropdownMenuItem>
                    ),
                  )}
                </DropdownMenuRadioGroup>
                <DropdownMenuSeparator />
              </>
            )}
            <DropdownMenuItem onSelect={checkForUpdates}>
              {newer ? "Download the newer model" : "Check for a newer model"}
            </DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenu>
        </span>
      )}
    </>
  );

  return (
    <div className="relative flex h-screen flex-col bg-background text-foreground">
      {/*
        The window's own title bar is hidden. The top row holds the window buttons (on a Mac)
        and the controls; the name and model sit under it. Dragging any empty part moves the window.
        The Mac's buttons sit 16px from the left and the top (tauri.conf.json's trafficLightPosition:
        AppKit keeps them 9px above the bottom of a bar it makes 14 + y tall), so their middle is
        23px down: the row is 46px tall to center the controls there, and the last icon ends 16px
        from the right (9px of row padding + 7px inside the button). On Windows the row ends in
        our own minimize, maximize and close (window-controls.tsx) instead. Off the Mac the name
        and model move up into the top row.
      */}
      <header data-tauri-drag-region className="shrink-0 border-b select-none">
        <div
          ref={topRow}
          data-tauri-drag-region
          className={cn("flex h-[46px] items-center justify-end gap-1", windows ? "ps-4 pe-0" : mac ? "ps-3 pe-[9px]" : "ps-4 pe-[9px]")}
        >
          {!mac && (
            <div data-tauri-drag-region className="me-auto flex shrink-0 items-center gap-3">
              {brand}
            </div>
          )}
          {/* A newer version of the app: never gives way, so it is always seen. */}
          <AppUpdate busy={recording} />
          {/* Chat: talk to it in Yiddish (its download is offered on first use). */}
          {ready && talkable && (
            <span data-give-way="talk" className="flex shrink-0">
              <Button
                variant={view === "talk" ? "secondary" : "ghost"}
                size="sm"
                className="h-7 gap-1.5 px-2.5 text-xs"
                aria-pressed={view === "talk"}
                disabled={recording}
                onClick={() => setView(view === "talk" ? "chat" : "talk")}
              >
                <MessageCircle className="size-3.5" />
                Chat
              </Button>
            </span>
          )}
          {/* Contribute is always here; it says Contributing while the switch in Settings is on. */}
          {ready && (
            <span data-give-way="contribute" className="flex shrink-0">
            <Button
              variant={view === "contribute" ? "secondary" : "ghost"}
              size="sm"
              className="h-7 px-2.5 text-xs"
              aria-pressed={view === "contribute"}
              disabled={recording && view !== "contribute"}
              onClick={() => setView(view === "contribute" ? "chat" : "contribute")}
            >
              {contributing ? "Contributing" : "Contribute"}
            </Button>
            </span>
          )}
          {status && (
            <span data-give-way="compute" className="flex shrink-0">
            <DropdownMenu>
              <Tooltip delayDuration={0}>
                <TooltipTrigger asChild>
                  <DropdownMenuTrigger asChild>
                    <Button variant="ghost" size="sm" className="h-7 gap-1 px-2 text-xs font-medium text-muted-foreground">
                      {status.compute.toUpperCase()}
                      <ChevronDown className="size-3.5 opacity-60" />
                    </Button>
                  </DropdownMenuTrigger>
                </TooltipTrigger>
                {status.compute === "gpu" && status.gpuName && <TooltipContent>{status.gpuName}</TooltipContent>}
                {status.cpuOnly && <TooltipContent>This model runs on the processor only</TooltipContent>}
              </Tooltip>
              <DropdownMenuContent align="end" className={cn("min-w-32", noGpu && "w-72")}>
                <DropdownMenuRadioGroup value={status.compute} onValueChange={setCompute}>
                  <Tooltip delayDuration={0}>
                    <TooltipTrigger asChild>
                      <DropdownMenuRadioItem value="gpu" disabled={!!noGpu}>
                        GPU
                      </DropdownMenuRadioItem>
                    </TooltipTrigger>
                    {status.gpuName && !noGpu && <TooltipContent side="left">{status.gpuName}</TooltipContent>}
                  </Tooltip>
                  <DropdownMenuRadioItem value="cpu">CPU</DropdownMenuRadioItem>
                </DropdownMenuRadioGroup>
                {/* A greyed-out GPU says why, right under it: a disabled item shows no tooltip. */}
                {noGpu && (
                  <>
                    <DropdownMenuSeparator />
                    <p className="px-2 py-1.5 text-xs leading-snug text-muted-foreground">{noGpu}</p>
                  </>
                )}
              </DropdownMenuContent>
            </DropdownMenu>
            </span>
          )}
          <span data-give-way="theme" className="flex shrink-0">
            <ThemeMenu />
          </span>
          <span data-give-way="settings" className="flex shrink-0">
          <Tooltip>
            <TooltipTrigger asChild>
              <Button size="icon" variant="ghost" className={ICON} onClick={() => setSettingsOpen(true)} aria-label="Settings">
                <Settings />
              </Button>
            </TooltipTrigger>
            <TooltipContent>Settings</TooltipContent>
          </Tooltip>
          </span>
          {windows && <WindowControls />}
        </div>
        {mac && (
          <div data-tauri-drag-region className="flex items-center gap-3 px-4 pt-1 pb-3">
            {brand}
          </div>
        )}
      </header>

      {pulling && ready && progress && (
        <div className="flex items-center gap-3 border-b px-4 py-2 text-xs text-muted-foreground">
          <span className="shrink-0">
            {downloading ? `Downloading ${modelName(downloading)}` : "Downloading the new model"}
          </span>
          <Bar value={progress.total ? (progress.done / progress.total) * 100 : 0} className="flex-1" />
        </div>
      )}

      {/* The messages run to the window's bottom edge, under the composer, which floats over
          them with a heavy blur; the last message can still scroll clear above it. */}
      <div className="relative flex min-h-0 flex-1 flex-col">
      {status && !ready ? (
        <ModelSetup progress={progress} busy={pulling} error={pullError} onDownload={pull} />
      ) : view === "contribute" ? (
        <ContributeView ready={ready} />
      ) : view === "talk" ? (
        <TalkView canHear={ready} />
      ) : (
        <main ref={scroller} className="flex-1 overflow-y-auto overscroll-contain">
          <div
            className="mx-auto flex w-full max-w-3xl flex-col gap-6 px-4 pt-6"
            style={{ paddingBottom: under + 24 }}
          >
            {entries.length === 0 && !recording && (
              <div className="flex flex-col items-center gap-3 py-24 text-center">
                <div className="flex size-12 items-center justify-center rounded-2xl border bg-card">
                  <Mic className="size-5" />
                </div>
                <h1 className="text-xl font-semibold tracking-tight">Say something in Yiddish</h1>
                <p className="text-sm text-muted-foreground">
                  {sharing && !owner
                    ? "Contribute is on: what you transcribe is sent to 3Yiddish. Switch it off in Settings."
                    : "Nothing leaves your computer."}
                </p>
              </div>
            )}
            {entries.map((entry) => (
              <EntryView
                key={entry.clip.id}
                entry={entry}
                models={status?.models ?? []}
                activeModel={status?.model ?? null}
                onRetry={(model) => transcribe(entry, model)}
                onRemove={() => remove(entry)}
                onContribute={() => contributeEntry(entry)}
              />
            ))}
          </div>
        </main>
      )}

      <footer
        ref={floating}
        style={{ right: gutter }}
        className={cn(
          "pointer-events-none absolute bottom-0 left-0 mx-auto max-w-3xl px-4 pb-4 *:pointer-events-auto",
          view !== "chat" && "hidden",
        )}
      >
        <Composer
          recording={recording}
          pushToTalk={ptt}
          levels={levels}
          seconds={seconds}
          disabled={!ready}
          onStart={start}
          onStop={stop}
          onCancel={cancel}
          onFiles={importFiles}
        />
      </footer>
      </div>

      <DownloadModelDialog
        model={asking}
        replaces={newer && asking?.version === newerOf(catalog)?.version ? (status?.model ?? undefined) : undefined}
        otherIsOmni={status?.cpuOnly} onOpenChange={(o) => !o && setAsking(null)} onDownload={download} />

      <SettingsDialog
        open={settingsOpen}
        onOpenChange={setSettingsOpen}
        shortcut={shortcut}
        onShortcut={setShortcut}
        // Its name with its version ("Omnilingual 2026.11.18-omni"); a model without a name by its version.
        model={status?.model ? (modelLabel && modelLabel !== status.model ? `${modelLabel} ${status.model}` : status.model) : null}
        activeModel={status?.model ?? null}
        appVersion={status?.appVersion}
        entries={entries.length}
        onRollback={rollback}
        onClearHistory={clearHistory}
        contributing={owner ? null : contributing}
        onContributing={setContribute}
      />


      {dragging && ready && (
        <div className="pointer-events-none absolute inset-2 flex items-center justify-center rounded-2xl border-2 border-dashed border-primary/60 bg-background/80 backdrop-blur-sm">
          <div className="flex flex-col items-center gap-2 text-sm">
            <FileAudio className="size-8" />
            Drop audio to transcribe it
          </div>
        </div>
      )}
    </div>
  );
}
