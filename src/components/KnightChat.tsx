import { useEffect, useRef, useState } from 'react';
import { getCurrentWebview } from '@tauri-apps/api/webview';
import {
  Activity,
  ArrowUp,
  BookmarkPlus,
  Bot,
  Check,
  ChevronDown,
  ExternalLink,
  FileDiff,
  FileText,
  FolderOpen,
  Globe,
  Image as ImageIcon,
  Layers,
  Loader2,
  Mic,
  PanelRight,
  Play,
  RotateCcw,
  Sparkles,
  Square,
  Terminal,
  Upload,
  X,
  Zap,
} from 'lucide-react';
import { formatCompactNumber, formatDurationMs } from '../lib/format';
import {
  inspectDroppedPaths,
  openExternalBrowser,
  savePastedImage,
  transcribeAudio,
} from '../lib/tauri';
import { useKnightStore } from '../store/knightStore';
import type { AgentRun, ChatAttachment, ProposedSubtask } from '../types/knight';
import { DiffModal } from './DiffModal';
import { MarkdownText } from './MarkdownText';
import { ModelPicker } from './ModelPicker';

export function KnightChat() {
  const {
    messages,
    chatLoading,
    streamingReply,
    streamingStatus,
    sendMessage,
    dispatchTask,
    dispatchAllTasks,
    resumePipelineFromStage,
    settings,
    saveSettings,
    presets,
    savePreset,
    usage,
    browserOpen,
    openInBrowserPane,
    closeBrowserPane,
    openLiveUsagePage,
    setActiveTab,
    setSelectedAgentId,
    activeProjectSlug,
    setActiveProjectSlug,
    sttStatus,
    agents,
    taskOverrides,
    dispatchedTaskAgents,
    collapsedPlans,
    setTaskOverride,
    togglePlanCollapsed,
    focusComposerTick,
    nowTick,
  } = useKnightStore();

  const [input, setInput] = useState('');
  const [pendingAttachments, setPendingAttachments] = useState<ChatAttachment[]>([]);
  const [isDragOver, setIsDragOver] = useState(false);
  const [presetsOpen, setPresetsOpen] = useState(false);
  const [diffAgent, setDiffAgent] = useState<AgentRun | null>(null);
  const [sttNoticeOpen, setSttNoticeOpen] = useState(false);
  const [recording, setRecording] = useState(false);
  const [transcribing, setTranscribing] = useState(false);
  const [sttError, setSttError] = useState<string | null>(null);
  const scrollRef = useRef<HTMLDivElement>(null);
  const textareaRef = useRef<HTMLTextAreaElement>(null);
  const mediaRecorderRef = useRef<MediaRecorder | null>(null);
  const audioChunksRef = useRef<BlobPart[]>([]);
  const mediaStreamRef = useRef<MediaStream | null>(null);
  const pttActiveRef = useRef(false);

  // Auto-focus composer when global Option+Shift+K shortcut triggers
  useEffect(() => {
    if (focusComposerTick > 0) {
      setTimeout(() => textareaRef.current?.focus(), 40);
    }
  }, [focusComposerTick]);

  // Keep feed scrolled smoothly during live token streaming
  useEffect(() => {
    if (chatLoading && streamingReply) {
      scrollRef.current?.scrollTo({
        top: scrollRef.current.scrollHeight,
      });
    }
  }, [chatLoading, streamingReply]);

  const runningAgents = agents.filter(
    (a) => a.status === 'running' || a.status === 'queued'
  );

  const startRecording = async () => {
    setSttError(null);
    if (recording || transcribing) return;
    if (!sttStatus?.ready) {
      setSttNoticeOpen((o) => !o);
      return;
    }
    if (!navigator.mediaDevices?.getUserMedia) {
      setSttError('Mikrofon-API wird in dieser Webview nicht unterstützt.');
      return;
    }

    try {
      const stream = await navigator.mediaDevices.getUserMedia({ audio: true });
      mediaStreamRef.current = stream;

      const candidates = ['audio/webm;codecs=opus', 'audio/webm', 'audio/mp4', 'audio/ogg'];
      const chosenMime = candidates.find((m) => MediaRecorder.isTypeSupported(m)) || '';
      const recorder = chosenMime
        ? new MediaRecorder(stream, { mimeType: chosenMime })
        : new MediaRecorder(stream);

      audioChunksRef.current = [];
      recorder.ondataavailable = (ev) => {
        if (ev.data && ev.data.size > 0) {
          audioChunksRef.current.push(ev.data);
        }
      };

      recorder.onstop = async () => {
        setRecording(false);
        mediaStreamRef.current?.getTracks().forEach((t) => t.stop());
        mediaStreamRef.current = null;

        const actualMime = recorder.mimeType || chosenMime || 'audio/webm';
        const blob = new Blob(audioChunksRef.current, { type: actualMime });
        audioChunksRef.current = [];
        if (blob.size === 0) return;

        setTranscribing(true);
        try {
          const buf = await blob.arrayBuffer();
          const bytes = Array.from(new Uint8Array(buf));
          const res = await transcribeAudio(bytes, 16000, actualMime);
          if (res.ok && res.text.trim()) {
            setInput((prev) =>
              prev.trim().length > 0 ? `${prev.trimEnd()} ${res.text.trim()}` : res.text.trim()
            );
          } else if (!res.ok) {
            setSttError(res.message);
          }
        } catch (err) {
          setSttError(String(err));
        } finally {
          setTranscribing(false);
        }
      };

      mediaRecorderRef.current = recorder;
      recorder.start();
      setRecording(true);
    } catch (err) {
      setSttError(`Mikrofonzugriff fehlgeschlagen: ${String(err)}`);
    }
  };

  const stopRecording = () => {
    if (mediaRecorderRef.current && mediaRecorderRef.current.state !== 'inactive') {
      mediaRecorderRef.current.stop();
    }
  };

  const toggleRecording = async () => {
    if (recording) {
      stopRecording();
    } else {
      await startRecording();
    }
  };

  // Option+Space (Alt+Space) Push-to-Talk
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.altKey && e.code === 'Space' && !e.repeat && sttStatus?.ready) {
        e.preventDefault();
        pttActiveRef.current = true;
        startRecording();
      }
    };
    const onKeyUp = (e: KeyboardEvent) => {
      if (pttActiveRef.current && (e.code === 'Space' || !e.altKey)) {
        pttActiveRef.current = false;
        stopRecording();
      }
    };
    window.addEventListener('keydown', onKeyDown);
    window.addEventListener('keyup', onKeyUp);
    return () => {
      window.removeEventListener('keydown', onKeyDown);
      window.removeEventListener('keyup', onKeyUp);
    };
  });

  // Native Tauri v2 Drag & Drop (folders, files, images)
  useEffect(() => {
    let cancelled = false;
    let unlisten: (() => void) | undefined;

    getCurrentWebview()
      .onDragDropEvent(async (event) => {
        if (cancelled) return;
        if (event.payload.type === 'enter' || event.payload.type === 'over') {
          setIsDragOver(true);
        } else if (event.payload.type === 'leave') {
          setIsDragOver(false);
        } else if (event.payload.type === 'drop') {
          setIsDragOver(false);
          const paths = event.payload.paths || [];
          if (paths.length === 0) return;
          try {
            const inspected = await inspectDroppedPaths(paths);
            if (!cancelled && inspected.length > 0) {
              setPendingAttachments((prev) => {
                const seen = new Set(prev.map((p) => p.path));
                const next = [...prev];
                for (const item of inspected) {
                  if (!seen.has(item.path)) {
                    seen.add(item.path);
                    next.push(item);
                  }
                }
                return next;
              });
            }
          } catch (err) {
            console.error('Drop inspect failed:', err);
          }
        }
      })
      .then((fn) => {
        if (cancelled) {
          fn();
        } else {
          unlisten = fn;
        }
      })
      .catch((err) => {
        console.error('Failed binding drag-drop listener:', err);
      });

    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, []);

  const handleClipboardImageFiles = async (imageFiles: File[]) => {
    for (const file of imageFiles) {
      try {
        const buf = await file.arrayBuffer();
        const bytes = Array.from(new Uint8Array(buf));
        const saved = await savePastedImage(
          bytes,
          file.type || 'image/png',
          file.name || undefined
        );
        setPendingAttachments((prev) => [...prev, saved]);
      } catch (err) {
        console.error('Failed saving pasted image:', err);
      }
    }
  };

  const extractClipboardImages = (cd: DataTransfer | null): File[] => {
    if (!cd) return [];
    const fromFiles = Array.from(cd.files || []).filter((f) =>
      f.type.startsWith('image/')
    );
    if (fromFiles.length > 0) return fromFiles;
    const fromItems: File[] = [];
    for (const item of Array.from(cd.items || [])) {
      if (item.kind === 'file' && item.type.startsWith('image/')) {
        const f = item.getAsFile();
        if (f) fromItems.push(f);
      }
    }
    return fromItems;
  };

  const handlePaste = async (e: React.ClipboardEvent<HTMLTextAreaElement>) => {
    const imgs = extractClipboardImages(e.clipboardData);
    if (imgs.length > 0) {
      // Prevent macOS from also pasting "Bildschirmfoto ..." text into the input
      e.preventDefault();
      await handleClipboardImageFiles(imgs);
    }
  };

  // Allow Cmd+V anywhere on the chat view when pasting a screenshot
  useEffect(() => {
    const onWindowPaste = async (e: ClipboardEvent) => {
      const target = e.target as HTMLElement | null;
      if (target && (target.tagName === 'TEXTAREA' || target.tagName === 'INPUT')) {
        return;
      }
      const imgs = extractClipboardImages(e.clipboardData);
      if (imgs.length > 0) {
        e.preventDefault();
        await handleClipboardImageFiles(imgs);
      }
    };
    window.addEventListener('paste', onWindowPaste);
    return () => window.removeEventListener('paste', onWindowPaste);
  }, []);

  const isDirectMode = settings?.knightMode === 'direct';

  const handleKnightModelChange = async (
    provider: string,
    model: string,
    reasoningEffort?: string
  ) => {
    if (!settings) return;
    if (isDirectMode) {
      await saveSettings({
        ...settings,
        defaultAgentProvider: provider,
        defaultAgentModel: model,
        defaultAgentReasoningEffort:
          reasoningEffort ?? settings.defaultAgentReasoningEffort,
      });
    } else {
      await saveSettings({
        ...settings,
        knightProvider: provider,
        knightModel: model,
        knightReasoningEffort: reasoningEffort ?? settings.knightReasoningEffort,
      });
    }
  };

  const handleSubmit = async (e?: React.FormEvent) => {
    e?.preventDefault();
    if ((!input.trim() && pendingAttachments.length === 0) || chatLoading) return;
    const val = input;
    const atts = pendingAttachments;
    setInput('');
    setPendingAttachments([]);
    await sendMessage(val, atts);
    setTimeout(() => {
      scrollRef.current?.scrollTo({
        top: scrollRef.current.scrollHeight,
        behavior: 'smooth',
      });
    }, 50);
  };

  const getTaskSelection = (key: string, task: ProposedSubtask) => {
    return (
      taskOverrides[key] || {
        provider: task.provider || settings?.defaultAgentProvider || 'claude',
        model: task.model || settings?.defaultAgentModel || 'opus',
        reasoningEffort:
          task.reasoningEffort || settings?.defaultAgentReasoningEffort || 'medium',
      }
    );
  };

  return (
    <div className="h-full flex flex-col relative knight-bloom overflow-hidden">
      {/* Native Drag & Drop Overlay */}
      {isDragOver && (
        <div className="pointer-events-none absolute inset-0 z-40 bg-[#09090b]/80 backdrop-blur-md flex items-center justify-center p-6">
          <div className="px-8 py-7 rounded-2xl border border-white/25 bg-[#111115]/95 knight-composer-glow flex flex-col items-center gap-2.5 text-center max-w-sm">
            <div className="w-10 h-10 rounded-full bg-white/[0.08] border border-white/15 flex items-center justify-center">
              <Upload className="w-4 h-4 text-white" />
            </div>
            <div className="text-[14px] font-medium text-white">
              Ordner, Dateien oder Bilder ablegen
            </div>
            <div className="text-[12px] text-zinc-400">
              Bestehende Projekte bearbeiten, Referenz-Ordner einbinden oder Screenshots analysieren
            </div>
          </div>
        </div>
      )}

      {/* Subtle Centered Knight Background Watermark */}
      <div className="pointer-events-none select-none absolute inset-0 flex items-center justify-center z-0">
        <div
          className={`relative flex items-center justify-center transition-opacity duration-500 ${
            messages.length === 0 ? 'opacity-[0.09]' : 'opacity-[0.03]'
          }`}
        >
          <div className="absolute w-64 h-64 rounded-full bg-white/25 blur-3xl" />
          <img
            src="/knight-logo.png"
            alt=""
            className="relative w-44 h-44 rounded-3xl object-contain mix-blend-screen"
          />
        </div>
      </div>

      {/* Top Bar */}
      <header
        data-tauri-drag-region
        className="relative z-10 h-12 px-5 border-b border-white/[0.08] flex items-center justify-between gap-3 shrink-0 bg-[#09090b]/80 backdrop-blur"
      >
        <div className="flex items-center gap-2.5 min-w-0">
          <div className="w-2 h-2 rounded-full bg-white knight-orb-subtle" />
          <span className="text-[13px] font-medium text-white">Knight</span>
          {activeProjectSlug && (
            <span className="ml-1 inline-flex items-center gap-1.5 px-2 py-0.5 rounded-md bg-white/[0.05] border border-white/[0.08] text-[11px] font-mono text-zinc-300">
              <FolderOpen className="w-3 h-3 text-zinc-400" />
              <span>{activeProjectSlug}</span>
              <button
                type="button"
                onClick={() => setActiveProjectSlug(null)}
                title="Projekt-Fokus lösen (neues Projekt starten)"
                className="text-zinc-500 hover:text-white transition"
              >
                <X className="w-3 h-3" />
              </button>
            </span>
          )}
        </div>

        <div className="flex items-center gap-2 shrink-0">
          <button
            onClick={() => openLiveUsagePage()}
            title="Live Usage Counter im Browser öffnen"
            className="flex items-center gap-2 px-2.5 py-1 rounded-lg bg-white/[0.04] hover:bg-white/[0.08] border border-white/[0.08] text-[11.5px] font-mono text-zinc-300 transition"
          >
            <Activity className="w-3.5 h-3.5 text-zinc-400" />
            <span>{formatCompactNumber(usage?.totalTokens ?? 0)} tok</span>
            <span className="text-zinc-500">·</span>
            <span>${(usage?.totalEstimatedCostUsd ?? 0).toFixed(2)}</span>
          </button>

          <button
            onClick={() =>
              browserOpen
                ? closeBrowserPane()
                : openInBrowserPane(useKnightStore.getState().browserUrl || '')
            }
            className={`flex items-center gap-1.5 px-2.5 py-1 rounded-lg border text-[12px] transition ${
              browserOpen
                ? 'bg-white text-black border-white font-medium'
                : 'bg-white/[0.04] hover:bg-white/[0.08] border-white/[0.08] text-zinc-300'
            }`}
          >
            <PanelRight className="w-3.5 h-3.5" />
            <span>Browser</span>
          </button>
        </div>
      </header>

      {/* Messages Feed */}
      <div
        ref={scrollRef}
        className="relative z-10 flex-1 overflow-y-auto px-6 py-6 space-y-5"
      >
        <div className="max-w-3xl mx-auto space-y-5 pb-28">
          {messages.map((msg) => (
            <div
              key={msg.id}
              className={`flex flex-col ${
                msg.role === 'user' ? 'items-end' : 'items-start'
              }`}
            >
              {msg.role === 'user' ? (
                <div className="max-w-[82%] px-4 py-2.5 rounded-2xl bg-white/[0.08] border border-white/[0.09] text-[13.5px] text-white leading-relaxed space-y-2">
                  {msg.attachments && msg.attachments.length > 0 && (
                    <div className="flex flex-wrap gap-2">
                      {msg.attachments.map((att) =>
                        att.kind === 'image' ? (
                          att.previewDataUrl ? (
                            <img
                              key={att.id}
                              src={att.previewDataUrl}
                              alt={att.name}
                              title={att.path}
                              className="w-24 h-24 rounded-lg object-cover border border-white/15"
                            />
                          ) : (
                            <span
                              key={att.id}
                              title={att.path}
                              className="inline-flex items-center gap-1.5 px-2 py-1 rounded-lg bg-white/[0.06] border border-white/10 text-[11.5px] font-mono text-zinc-200"
                            >
                              <ImageIcon className="w-3 h-3 text-zinc-400" />
                              {att.name}
                            </span>
                          )
                        ) : (
                          <span
                            key={att.id}
                            title={att.path}
                            className="inline-flex items-center gap-1.5 px-2.5 py-1 rounded-lg bg-white/[0.06] border border-white/10 text-[11.5px] font-mono text-zinc-200"
                          >
                            {att.kind === 'folder' ? (
                              <FolderOpen className="w-3 h-3 text-zinc-400" />
                            ) : (
                              <FileText className="w-3 h-3 text-zinc-400" />
                            )}
                            <span>{att.name}</span>
                            {att.kind === 'folder' && att.filesPreview.length > 0 && (
                              <span className="text-[10px] text-zinc-400">
                                ({att.filesPreview.length})
                              </span>
                            )}
                          </span>
                        )
                      )}
                    </div>
                  )}
                  <div className="whitespace-pre-wrap">{msg.content}</div>
                </div>
              ) : (
                <div className="w-full space-y-3">
                  <div className="flex items-start gap-3">
                    <div className="w-6 h-6 rounded-full bg-white/[0.07] border border-white/15 flex items-center justify-center shrink-0 mt-0.5">
                      <Sparkles className="w-3 h-3 text-white" />
                    </div>
                    <div className="flex-1 min-w-0">
                      <MarkdownText content={msg.content} />
                      {msg.meta && (
                        <div className="mt-1.5 text-[11px] font-mono text-zinc-500">
                          {msg.meta.tokens} tokens ·{' '}
                          {formatDurationMs(msg.meta.durationMs || 0, true)} · $
                          {(msg.meta.costUsd || 0).toFixed(4)}
                        </div>
                      )}
                    </div>
                  </div>

                  {/* Proposed Sub-Agent Tasks Card with Stage Stepper & Resume */}
                  {msg.proposedTasks && msg.proposedTasks.length > 0 && (() => {
                    const tasks = msg.proposedTasks;
                    const isCollapsed = !!collapsedPlans[msg.id];
                    const linkedAgents = tasks.map((_, idx) => {
                      const agentId = dispatchedTaskAgents[`${msg.id}-${idx}`];
                      return agentId ? agents.find((a) => a.id === agentId) : undefined;
                    });
                    const startedCount = linkedAgents.filter(Boolean).length;
                    const runningCount = linkedAgents.filter(
                      (a) => a?.status === 'running' || a?.status === 'queued'
                    ).length;
                    const completedCount = linkedAgents.filter(
                      (a) => a?.status === 'completed'
                    ).length;
                    const failedCount = linkedAgents.filter(
                      (a) => a?.status === 'failed' || a?.status === 'cancelled'
                    ).length;
                    const allStarted = startedCount === tasks.length;

                    const stageNumbers = Array.from(
                      new Set(tasks.map((t) => t.stage ?? 1))
                    ).sort((a, b) => a - b);
                    const hasPipeline = stageNumbers.length > 1;
                    const firstIncompleteStage = stageNumbers.find((st) =>
                      tasks.some((t, i) => {
                        if ((t.stage ?? 1) !== st) return false;
                        const ag = linkedAgents[i];
                        return !ag || ag.status !== 'completed';
                      })
                    );
                    const canResumeStage =
                      firstIncompleteStage !== undefined &&
                      startedCount > 0 &&
                      runningCount === 0 &&
                      (failedCount > 0 || startedCount < tasks.length);

                    return (
                      <div className="ml-9 rounded-xl bg-[#0f0f13]/95 border border-white/[0.09]">
                        <div className="px-4 py-2.5 flex items-center justify-between gap-2">
                          <button
                            type="button"
                            onClick={() => togglePlanCollapsed(msg.id)}
                            className="flex items-center gap-2 text-[12px] font-medium text-zinc-200 hover:text-white transition text-left min-w-0"
                          >
                            <ChevronDown
                              className={`w-3.5 h-3.5 text-white/45 transition-transform shrink-0 ${
                                isCollapsed ? '-rotate-90' : ''
                              }`}
                            />
                            <Bot className="w-3.5 h-3.5 shrink-0" />
                            <span className="truncate">
                              Delegationsplan ({tasks.length} Sub-Agent{tasks.length > 1 ? 's' : ''})
                            </span>
                            {startedCount > 0 && (
                              <span className="text-[11px] font-mono text-white/45 shrink-0">
                                · {startedCount}/{tasks.length} gestartet
                                {runningCount > 0 ? ` · ${runningCount} läuft` : ''}
                                {completedCount > 0 ? ` · ${completedCount} fertig` : ''}
                                {failedCount > 0 ? ` · ${failedCount} abgebrochen` : ''}
                              </span>
                            )}
                          </button>

                          <div className="flex items-center gap-1.5 shrink-0">
                            {canResumeStage && (
                              <button
                                type="button"
                                onClick={() =>
                                  resumePipelineFromStage(tasks, msg.id, firstIncompleteStage!)
                                }
                                className="flex items-center gap-1.5 px-2.5 py-1 rounded-lg bg-white text-black text-[11.5px] font-medium hover:bg-zinc-200 transition"
                              >
                                <RotateCcw className="w-3 h-3" />
                                Ab Stufe {firstIncompleteStage} fortsetzen
                              </button>
                            )}
                            {allStarted && !canResumeStage ? (
                              <span className="flex items-center gap-1 px-2.5 py-1 rounded-lg bg-white/[0.06] border border-white/[0.08] text-[11.5px] text-white/75 shrink-0">
                                <Check className="w-3 h-3" />
                                Gestartet
                              </span>
                            ) : !canResumeStage ? (
                              <button
                                onClick={() => {
                                  const resolved = tasks.map((t, idx) => {
                                    const sel = getTaskSelection(`${msg.id}-${idx}`, t);
                                    return {
                                      ...t,
                                      provider: sel.provider,
                                      model: sel.model,
                                      reasoningEffort: sel.reasoningEffort,
                                    };
                                  });
                                  dispatchAllTasks(resolved, msg.id);
                                }}
                                className="flex items-center gap-1.5 px-2.5 py-1 rounded-lg bg-white text-black text-[11.5px] font-medium hover:bg-zinc-200 transition shrink-0"
                              >
                                <Play className="w-3 h-3" />
                                Alle starten
                              </button>
                            ) : null}
                          </div>
                        </div>

                        {hasPipeline && (
                          <div className="px-4 py-2 border-t border-white/[0.06] flex flex-wrap items-center gap-1.5 text-[11px] font-mono">
                            {stageNumbers.map((st, sIdx) => {
                              const stAgents = tasks
                                .map((t, i) => ((t.stage ?? 1) === st ? linkedAgents[i] : 'skip'))
                                .filter((x): x is AgentRun | undefined => x !== 'skip');
                              const allDone =
                                stAgents.length > 0 &&
                                stAgents.every((a) => a?.status === 'completed');
                              const anyRun = stAgents.some(
                                (a) => a?.status === 'running' || a?.status === 'queued'
                              );
                              const anyFail = stAgents.some(
                                (a) => a?.status === 'failed' || a?.status === 'cancelled'
                              );
                              return (
                                <div key={st} className="flex items-center gap-1.5">
                                  <span
                                    className={`inline-flex items-center gap-1 px-2 py-0.5 rounded-md border ${
                                      allDone
                                        ? 'bg-white/[0.08] border-white/15 text-zinc-200'
                                        : anyRun
                                        ? 'bg-white text-black border-white font-medium'
                                        : anyFail
                                        ? 'bg-rose-500/10 border-rose-500/30 text-rose-200'
                                        : 'bg-white/[0.02] border-white/[0.06] text-zinc-500'
                                    }`}
                                  >
                                    <span>Stufe {st}</span>
                                    <span>
                                      {allDone
                                        ? '✓'
                                        : anyRun
                                        ? '●'
                                        : anyFail
                                        ? '!'
                                        : '○'}
                                    </span>
                                  </span>
                                  {sIdx < stageNumbers.length - 1 && (
                                    <span className="text-zinc-600">→</span>
                                  )}
                                </div>
                              );
                            })}
                          </div>
                        )}

                        {!isCollapsed && (
                          <div className="divide-y divide-white/[0.06] border-t border-white/[0.08]">
                            {tasks.map((task, idx) => {
                              const key = `${msg.id}-${idx}`;
                              const sel = getTaskSelection(key, task);
                              const linkedAgent = linkedAgents[idx];
                              const isRunning =
                                linkedAgent?.status === 'running' ||
                                linkedAgent?.status === 'queued';
                              const isRetryable =
                                linkedAgent?.status === 'failed' ||
                                linkedAgent?.status === 'cancelled';

                              return (
                                <div key={key} className="p-3.5 space-y-2">
                                  <div className="flex items-center justify-between gap-2">
                                    <div className="min-w-0">
                                      <span className="text-[12.5px] font-medium text-white">
                                        {task.role}
                                      </span>
                                      {task.stage && task.stage > 1 && (
                                        <span className="ml-2 px-1.5 py-0.5 rounded bg-white/[0.05] border border-white/[0.08] text-[10px] font-mono text-zinc-300">
                                          Stufe {task.stage}
                                        </span>
                                      )}
                                      <span className="ml-2 text-[11px] font-mono text-zinc-500">
                                        ~/{task.projectSlug}
                                      </span>
                                    </div>
                                    <div className="flex items-center gap-2 shrink-0">
                                      <ModelPicker
                                        provider={sel.provider}
                                        model={sel.model}
                                        reasoningEffort={sel.reasoningEffort}
                                        compact
                                        direction="down"
                                        onChange={(p, m, eff) =>
                                          setTaskOverride(key, {
                                            provider: p,
                                            model: m,
                                            reasoningEffort: eff,
                                          })
                                        }
                                      />
                                      {linkedAgent ? (
                                        <div className="flex items-center gap-1.5">
                                          {isRetryable && (
                                            <button
                                              type="button"
                                              onClick={() =>
                                                dispatchTask(
                                                  {
                                                    ...task,
                                                    provider: sel.provider,
                                                    model: sel.model,
                                                    reasoningEffort: sel.reasoningEffort,
                                                    prompt: `Fortsetzung nach Unterbrechung: Prüfe zuerst die bereits vorhandenen Dateien im Projektordner und stelle nur noch die fehlenden Teile fertig.\n\n${task.prompt}`,
                                                  },
                                                  key
                                                )
                                              }
                                              title="Task fortsetzen / wiederholen"
                                              className="flex items-center gap-1 px-2 py-1 rounded-md bg-white text-black text-[11.5px] font-medium hover:bg-zinc-200 transition"
                                            >
                                              <RotateCcw className="w-3 h-3" />
                                              Retry
                                            </button>
                                          )}
                                          <button
                                            onClick={() => {
                                              setSelectedAgentId(linkedAgent.id);
                                              setActiveTab('agents');
                                            }}
                                            className="flex items-center gap-1.5 px-2.5 py-1 rounded-md bg-white/[0.06] hover:bg-white/[0.11] border border-white/10 text-[11.5px] text-white/85 transition"
                                          >
                                            {isRunning && (
                                              <span className="w-1.5 h-1.5 rounded-full bg-white animate-pulse" />
                                            )}
                                            <span>
                                              {isRunning
                                                ? 'Läuft'
                                                : linkedAgent.status === 'completed'
                                                ? 'Fertig ✓'
                                                : linkedAgent.status}
                                            </span>
                                          </button>
                                        </div>
                                      ) : (
                                        <button
                                          onClick={() =>
                                            dispatchTask(
                                              {
                                                ...task,
                                                provider: sel.provider,
                                                model: sel.model,
                                                reasoningEffort: sel.reasoningEffort,
                                              },
                                              key
                                            )
                                          }
                                          className="px-2.5 py-1 rounded-md bg-white/[0.08] hover:bg-white/[0.14] border border-white/10 text-[11.5px] text-white transition"
                                        >
                                          Starten
                                        </button>
                                      )}
                                    </div>
                                  </div>
                                  <p className="text-[12px] text-zinc-400 leading-relaxed">
                                    {task.prompt}
                                  </p>
                                </div>
                              );
                            })}
                          </div>
                        )}
                      </div>
                    );
                  })()}

                  {/* Agent Completion Action Bar */}
                  {msg.completedAgent && (() => {
                    const ca = msg.completedAgent;
                    const showBrowser = Boolean(ca.suggestBrowser && ca.previewUrl);
                    const isFailed = ca.status === 'failed';

                    return (
                      <div className="ml-9 space-y-2">
                        {isFailed && ca.summary && (
                          <div className="p-3 rounded-xl bg-[#0f0f13]/95 border border-white/[0.1] text-[12px] font-mono text-zinc-400 whitespace-pre-wrap break-words">
                            {ca.summary}
                          </div>
                        )}
                        <div className="flex flex-wrap items-center gap-2">
                          {showBrowser && ca.previewUrl && (
                            <>
                              <button
                                onClick={() => openInBrowserPane(ca.previewUrl!)}
                                className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-white text-black text-[12px] font-medium hover:bg-zinc-200 transition"
                              >
                                <Globe className="w-3.5 h-3.5" />
                                Ja, im In-App-Browser öffnen
                              </button>
                              <button
                                onClick={() => openExternalBrowser(ca.previewUrl!, 'safari')}
                                className="flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg bg-white/[0.06] hover:bg-white/[0.1] border border-white/[0.08] text-[12px] text-zinc-200 transition"
                              >
                                <ExternalLink className="w-3 h-3" />
                                Safari
                              </button>
                              <button
                                onClick={() => openExternalBrowser(ca.previewUrl!, 'chrome')}
                                className="flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg bg-white/[0.06] hover:bg-white/[0.1] border border-white/[0.08] text-[12px] text-zinc-200 transition"
                              >
                                <ExternalLink className="w-3 h-3" />
                                Chrome
                              </button>
                            </>
                          )}
                          {ca.checkpointId &&
                            ca.modifiedFiles &&
                            ca.modifiedFiles.length > 0 && (
                              <button
                                type="button"
                                onClick={() => setDiffAgent(ca)}
                                className="flex items-center gap-1.5 px-2.5 py-1 rounded-lg bg-white/[0.04] hover:bg-white/[0.09] border border-white/[0.08] text-[11.5px] text-zinc-300 hover:text-white transition"
                              >
                                <FileDiff className="w-3 h-3" />
                                Diff ({ca.modifiedFiles.length})
                              </button>
                            )}
                          <button
                            onClick={() => {
                              setSelectedAgentId(ca.id);
                              setActiveTab('agents');
                            }}
                            className="flex items-center gap-1.5 px-2.5 py-1 rounded-lg bg-white/[0.03] hover:bg-white/[0.08] border border-white/[0.07] text-[11.5px] text-zinc-400 hover:text-zinc-200 transition"
                          >
                            <Terminal className="w-3 h-3" />
                            Logs ansehen
                          </button>
                        </div>
                      </div>
                    );
                  })()}
                </div>
              )}
            </div>
          ))}

          {chatLoading && (
            <div className="w-full space-y-2">
              <div className="flex items-start gap-3">
                <div className="w-6 h-6 rounded-full bg-white/[0.07] border border-white/15 flex items-center justify-center shrink-0 mt-0.5">
                  <Sparkles className="w-3 h-3 text-white animate-pulse" />
                </div>
                <div className="flex-1 min-w-0 space-y-2">
                  {streamingReply ? (
                    <MarkdownText content={streamingReply} />
                  ) : (
                    <div className="flex items-center gap-2.5 text-[12.5px] text-zinc-400 pt-0.5">
                      <span className="w-1.5 h-1.5 rounded-full bg-white knight-orb animate-pulse" />
                      <span>{streamingStatus || 'Knight denkt nach...'}</span>
                    </div>
                  )}
                </div>
              </div>
            </div>
          )}
        </div>
      </div>

      {/* Floating Raycast-style Composer with Bottom Model Picker */}
      <div className="relative z-20 px-6 pb-5 pt-2 shrink-0">
        <div className="max-w-3xl mx-auto">
          {runningAgents.length > 0 && (
            <div className="mb-2.5 space-y-1.5">
              {runningAgents.map((a) => {
                const elapsedMs = Math.max(0, nowTick - new Date(a.startedAt).getTime());
                const tok = a.inputTokens + a.outputTokens;
                const cachedTok = a.cachedTokens ?? 0;
                return (
                  <button
                    key={a.id}
                    type="button"
                    onClick={() => {
                      setSelectedAgentId(a.id);
                      setActiveTab('agents');
                    }}
                    className="w-full px-3 py-2 rounded-xl bg-[#0f0f13]/95 border border-white/[0.09] hover:border-white/20 flex items-center justify-between gap-3 text-left transition"
                  >
                    <span className="flex items-center gap-2 min-w-0">
                      <span className="w-1.5 h-1.5 rounded-full bg-white knight-orb-subtle animate-pulse shrink-0" />
                      <span className="text-[12px] font-medium text-white shrink-0">
                        {a.role}
                      </span>
                      <span className="text-[11.5px] font-mono text-white/50 truncate">
                        {a.currentActivity || `${a.provider} / ${a.model}`}
                      </span>
                    </span>
                    <span className="flex items-center gap-2 text-[11px] font-mono text-white/45 shrink-0">
                      {tok > 0 && <span>{tok.toLocaleString()} tok</span>}
                      {cachedTok > 0 && (
                        <span className="text-white/30">· {formatCompactNumber(cachedTok)} cached</span>
                      )}
                      <span>{formatDurationMs(elapsedMs, false)}</span>
                    </span>
                  </button>
                );
              })}
            </div>
          )}

          {(sttNoticeOpen || sttError) && (
            <div className="mb-2.5 p-3 rounded-xl bg-[#121217] border border-white/[0.12] text-[12px] text-zinc-300 flex items-center justify-between gap-3">
              <div>
                <span className="font-medium text-white">Speech-to-Text:</span>{' '}
                {sttError || sttStatus?.message}
              </div>
              <button
                onClick={() => {
                  setSttNoticeOpen(false);
                  setSttError(null);
                  setActiveTab(sttStatus?.ready ? 'settings' : 'providers');
                }}
                className="px-2.5 py-1 rounded-lg bg-white/[0.08] hover:bg-white/[0.14] text-white shrink-0"
              >
                {sttStatus?.ready ? 'Settings' : 'Providers'}
              </button>
            </div>
          )}

          <form
            onSubmit={handleSubmit}
            className="rounded-2xl bg-[#111115]/95 backdrop-blur-xl knight-composer-glow p-3 space-y-2.5"
          >
            {pendingAttachments.length > 0 && (
              <div className="flex flex-wrap items-center gap-2 pb-1">
                {pendingAttachments.map((att) =>
                  att.kind === 'image' ? (
                    <div
                      key={att.id}
                      title={att.path}
                      className="relative group rounded-lg overflow-hidden border border-white/15 bg-black/40"
                    >
                      {att.previewDataUrl ? (
                        <img
                          src={att.previewDataUrl}
                          alt={att.name}
                          className="w-12 h-12 object-cover"
                        />
                      ) : (
                        <div className="w-12 h-12 flex items-center justify-center">
                          <ImageIcon className="w-4 h-4 text-zinc-400" />
                        </div>
                      )}
                      <button
                        type="button"
                        onClick={() =>
                          setPendingAttachments((prev) =>
                            prev.filter((item) => item.id !== att.id)
                          )
                        }
                        title="Entfernen"
                        className="absolute top-0.5 right-0.5 w-4 h-4 rounded-full bg-black/80 text-white flex items-center justify-center opacity-0 group-hover:opacity-100 transition"
                      >
                        <X className="w-2.5 h-2.5" />
                      </button>
                    </div>
                  ) : (
                    <div
                      key={att.id}
                      title={att.path}
                      className="inline-flex items-center gap-1.5 px-2.5 py-1 rounded-lg bg-white/[0.06] border border-white/10 text-[11.5px] font-mono text-zinc-200 max-w-[240px]"
                    >
                      {att.kind === 'folder' ? (
                        <FolderOpen className="w-3.5 h-3.5 text-zinc-400 shrink-0" />
                      ) : (
                        <FileText className="w-3.5 h-3.5 text-zinc-400 shrink-0" />
                      )}
                      <span className="truncate">{att.name}</span>
                      {att.kind === 'folder' && att.filesPreview.length > 0 && (
                        <span className="text-[10px] text-zinc-500 shrink-0">
                          {att.filesPreview.length} Dateien
                        </span>
                      )}
                      <button
                        type="button"
                        onClick={() =>
                          setPendingAttachments((prev) =>
                            prev.filter((item) => item.id !== att.id)
                          )
                        }
                        title="Entfernen"
                        className="text-zinc-500 hover:text-white transition shrink-0 ml-0.5"
                      >
                        <X className="w-3 h-3" />
                      </button>
                    </div>
                  )
                )}
              </div>
            )}

            <textarea
              ref={textareaRef}
              rows={1}
              value={input}
              onChange={(e) => setInput(e.target.value)}
              onPaste={handlePaste}
              onKeyDown={(e) => {
                if (e.key === 'Enter' && !e.shiftKey) {
                  e.preventDefault();
                  handleSubmit();
                }
              }}
              placeholder={
                isDirectMode ? 'Direkt an Sub-Agent...' : 'Aufgabe an Knight...'
              }
              className="w-full bg-transparent px-1.5 py-1 text-[13.5px] text-white placeholder:text-zinc-500 focus:outline-none resize-none max-h-36"
            />

            <div className="flex items-center justify-between gap-2 pt-0.5">
              <div className="flex items-center gap-1.5">
                <button
                  type="button"
                  onClick={() => {
                    if (settings) {
                      saveSettings({
                        ...settings,
                        knightMode: isDirectMode ? 'orchestrator' : 'direct',
                      });
                    }
                  }}
                  title={
                    isDirectMode
                      ? 'Direkt-Modus aktiv (Prompt geht 1:1 an Sub-Agent) — klicken für Orchestrator'
                      : 'Orchestrator aktiv (Knight plant & delegiert) — klicken für Direkt-Modus'
                  }
                  className={`flex items-center gap-1.5 px-2 py-1 rounded-lg border text-[11px] font-mono transition ${
                    isDirectMode
                      ? 'bg-white/[0.08] border-white/20 text-white'
                      : 'bg-transparent border-transparent text-white/45 hover:text-white/80 hover:bg-white/[0.05]'
                  }`}
                >
                  <span
                    className={`w-1.5 h-1.5 rounded-full ${
                      isDirectMode ? 'bg-white' : 'bg-white/30'
                    }`}
                  />
                  <span>{isDirectMode ? 'Direkt' : 'Orchestrator'}</span>
                </button>

                <ModelPicker
                  provider={
                    isDirectMode
                      ? settings?.defaultAgentProvider || 'claude'
                      : settings?.knightProvider || 'claude'
                  }
                  model={
                    isDirectMode
                      ? settings?.defaultAgentModel || 'opus'
                      : settings?.knightModel || 'opus'
                  }
                  reasoningEffort={
                    isDirectMode
                      ? settings?.defaultAgentReasoningEffort
                      : settings?.knightReasoningEffort
                  }
                  onChange={handleKnightModelChange}
                  direction="up"
                />

                {!isDirectMode && (
                  <button
                    type="button"
                    onClick={() => {
                      if (settings) {
                        saveSettings({ ...settings, autoDispatch: !settings.autoDispatch });
                      }
                    }}
                    title={
                      settings?.autoDispatch
                        ? 'Auto-Dispatch aktiv: Agents starten sofort'
                        : 'Auto-Dispatch aus: Pläne erst bestätigen'
                    }
                    className={`p-1.5 rounded-lg border transition ${
                      settings?.autoDispatch
                        ? 'bg-white/[0.1] border-white/25 text-white knight-orb-subtle'
                        : 'bg-transparent border-transparent text-white/35 hover:text-white/75 hover:bg-white/[0.05]'
                    }`}
                  >
                    <Zap className="w-3.5 h-3.5" />
                  </button>
                )}

                <div className="relative">
                  <button
                    type="button"
                    onClick={() => setPresetsOpen((o) => !o)}
                    title="Workflow-Presets"
                    className={`p-1.5 rounded-lg border transition ${
                      presetsOpen
                        ? 'bg-white/[0.08] border-white/15 text-white'
                        : 'bg-transparent border-transparent text-white/35 hover:text-white/75 hover:bg-white/[0.05]'
                    }`}
                  >
                    <Layers className="w-3.5 h-3.5" />
                  </button>

                  {presetsOpen && (
                    <div className="absolute left-0 bottom-full mb-2 w-72 rounded-xl bg-[#121217] border border-white/[0.12] shadow-2xl p-1.5 z-50 space-y-1">
                      {presets.map((preset) => (
                        <button
                          key={preset.id}
                          type="button"
                          onClick={() => {
                            setInput(preset.promptTemplate);
                            setPresetsOpen(false);
                            setTimeout(() => textareaRef.current?.focus(), 20);
                          }}
                          className="w-full text-left px-2.5 py-2 rounded-lg hover:bg-white/[0.07] transition"
                        >
                          <div className="flex items-center justify-between text-[12px] text-white font-medium">
                            <span>{preset.name}</span>
                            {preset.reasoningEffort && (
                              <span className="text-[10px] font-mono text-zinc-500">
                                {preset.reasoningEffort}
                              </span>
                            )}
                          </div>
                          <div className="text-[11px] text-zinc-500 truncate mt-0.5">
                            {preset.description}
                          </div>
                        </button>
                      ))}
                      {input.trim().length > 0 && (
                        <>
                          <div className="my-1 border-t border-white/[0.08]" />
                          <button
                            type="button"
                            onClick={async () => {
                              const promptText = input.trim();
                              const shortTitle = promptText.slice(0, 28);
                              await savePreset({
                                id: `preset-${Date.now()}`,
                                name: shortTitle,
                                description: 'Gespeicherter Workflow',
                                promptTemplate: promptText,
                                provider: settings?.knightProvider,
                                model: settings?.knightModel,
                                reasoningEffort: settings?.knightReasoningEffort,
                              });
                              setPresetsOpen(false);
                            }}
                            className="w-full text-left px-2.5 py-1.5 rounded-lg bg-white/[0.05] hover:bg-white/[0.1] text-[11.5px] text-zinc-200 flex items-center gap-1.5 transition"
                          >
                            <BookmarkPlus className="w-3.5 h-3.5" />
                            Aktuellen Prompt als Preset sichern
                          </button>
                        </>
                      )}
                    </div>
                  )}
                </div>
              </div>

              <div className="flex items-center gap-1.5">
                <button
                  type="button"
                  onClick={toggleRecording}
                  disabled={transcribing}
                  title={
                    recording
                      ? 'Aufnahme stoppen & transkribieren'
                      : sttStatus?.ready
                      ? 'Sprache aufnehmen (Groq Whisper)'
                      : 'Speech-to-Text (Groq Key unter Providers hinterlegen)'
                  }
                  className={`p-2 rounded-xl border transition ${
                    recording
                      ? 'bg-white text-black border-white knight-orb animate-pulse'
                      : transcribing
                      ? 'bg-white/[0.08] text-white border-white/15'
                      : 'text-zinc-400 hover:text-white hover:bg-white/[0.07] border-transparent hover:border-white/[0.08]'
                  }`}
                >
                  {transcribing ? (
                    <Loader2 className="w-4 h-4 animate-spin" />
                  ) : recording ? (
                    <Square className="w-4 h-4 fill-current" />
                  ) : (
                    <Mic className="w-4 h-4" />
                  )}
                </button>

                <button
                  type="submit"
                  disabled={
                    chatLoading || (!input.trim() && pendingAttachments.length === 0)
                  }
                  className="p-2 rounded-xl bg-white text-black hover:bg-zinc-200 disabled:opacity-30 disabled:hover:bg-white transition"
                >
                  <ArrowUp className="w-4 h-4" />
                </button>
              </div>
            </div>
          </form>
        </div>
      </div>

      {diffAgent && (
        <DiffModal
          agentId={diffAgent.id}
          role={diffAgent.role}
          projectSlug={diffAgent.projectSlug}
          rolledBack={diffAgent.rolledBack}
          onClose={() => setDiffAgent(null)}
        />
      )}
    </div>
  );
}
