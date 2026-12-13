import { useEffect, useRef, useState } from 'react';
import {
  Activity,
  ArrowUp,
  Bot,
  Check,
  ChevronDown,
  ExternalLink,
  FolderOpen,
  Globe,
  Loader2,
  Mic,
  PanelRight,
  Play,
  Search,
  Sparkles,
  Square,
  Terminal,
  X,
  Zap,
} from 'lucide-react';
import { openExternalBrowser, transcribeAudio } from '../lib/tauri';
import { useKnightStore } from '../store/knightStore';
import type { ProposedSubtask } from '../types/knight';
import { MarkdownText } from './MarkdownText';
import { ModelPicker } from './ModelPicker';

export function KnightChat() {
  const {
    messages,
    chatLoading,
    sendMessage,
    dispatchTask,
    dispatchAllTasks,
    settings,
    saveSettings,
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
    setCommandPaletteOpen,
    nowTick,
  } = useKnightStore();

  const [input, setInput] = useState('');
  const [sttNoticeOpen, setSttNoticeOpen] = useState(false);
  const [recording, setRecording] = useState(false);
  const [transcribing, setTranscribing] = useState(false);
  const [sttError, setSttError] = useState<string | null>(null);
  const scrollRef = useRef<HTMLDivElement>(null);
  const mediaRecorderRef = useRef<MediaRecorder | null>(null);
  const audioChunksRef = useRef<BlobPart[]>([]);
  const mediaStreamRef = useRef<MediaStream | null>(null);
  const pttActiveRef = useRef(false);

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

  const handleKnightModelChange = async (
    provider: string,
    model: string,
    reasoningEffort?: string
  ) => {
    if (!settings) return;
    await saveSettings({
      ...settings,
      knightProvider: provider,
      knightModel: model,
      knightReasoningEffort: reasoningEffort ?? settings.knightReasoningEffort,
    });
  };

  const handleSubmit = async (e?: React.FormEvent) => {
    e?.preventDefault();
    if (!input.trim() || chatLoading) return;
    const val = input;
    setInput('');
    await sendMessage(val);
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
            onClick={() => setCommandPaletteOpen(true)}
            title="Command Palette (⌘K)"
            className="hidden sm:flex items-center gap-1.5 px-2 py-1 rounded-lg bg-white/[0.04] hover:bg-white/[0.08] border border-white/[0.08] text-[11px] font-mono text-zinc-400 hover:text-white transition"
          >
            <Search className="w-3 h-3" />
            <span>⌘K</span>
          </button>

          <button
            onClick={() => openLiveUsagePage()}
            title="Live Usage Counter im Browser öffnen"
            className="flex items-center gap-2 px-2.5 py-1 rounded-lg bg-white/[0.04] hover:bg-white/[0.08] border border-white/[0.08] text-[11.5px] font-mono text-zinc-300 transition"
          >
            <Activity className="w-3.5 h-3.5 text-zinc-400" />
            <span>{(usage?.totalTokens ?? 0).toLocaleString()} tok</span>
            {(usage?.averageTokensPerSecond ?? 0) > 0 && (
              <>
                <span className="text-zinc-500">·</span>
                <span>{usage!.averageTokensPerSecond.toFixed(1)} tok/s</span>
              </>
            )}
            <span className="text-zinc-500">·</span>
            <span>${(usage?.totalEstimatedCostUsd ?? 0).toFixed(4)}</span>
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
                <div className="max-w-[82%] px-4 py-2.5 rounded-2xl bg-white/[0.08] border border-white/[0.09] text-[13.5px] text-white leading-relaxed whitespace-pre-wrap">
                  {msg.content}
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
                          {((msg.meta.durationMs || 0) / 1000).toFixed(1)}s · $
                          {(msg.meta.costUsd || 0).toFixed(4)}
                        </div>
                      )}
                    </div>
                  </div>

                  {/* Proposed Sub-Agent Tasks Card */}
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
                      (a) => a?.status === 'failed'
                    ).length;
                    const allStarted = startedCount === tasks.length;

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
                                {failedCount > 0 ? ` · ${failedCount} failed` : ''}
                              </span>
                            )}
                          </button>

                          {allStarted ? (
                            <span className="flex items-center gap-1 px-2.5 py-1 rounded-lg bg-white/[0.06] border border-white/[0.08] text-[11.5px] text-white/75 shrink-0">
                              <Check className="w-3 h-3" />
                              Gestartet
                            </span>
                          ) : (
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
                          )}
                        </div>

                        {!isCollapsed && (
                          <div className="divide-y divide-white/[0.06] border-t border-white/[0.08]">
                            {tasks.map((task, idx) => {
                              const key = `${msg.id}-${idx}`;
                              const sel = getTaskSelection(key, task);
                              const linkedAgent = linkedAgents[idx];
                              const isRunning =
                                linkedAgent?.status === 'running' ||
                                linkedAgent?.status === 'queued';

                              return (
                                <div key={key} className="p-3.5 space-y-2">
                                  <div className="flex items-center justify-between gap-2">
                                    <div className="min-w-0">
                                      <span className="text-[12.5px] font-medium text-white">
                                        {task.role}
                                      </span>
                                      {task.stage && task.stage > 1 && (
                                        <span className="ml-2 px-1.5 py-0.5 rounded bg-white/[0.05] border border-white/[0.08] text-[10px] font-mono text-zinc-300">
                                          Stage {task.stage}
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

                  {/* Agent Completion Action Card */}
                  {msg.completedAgent && (
                    <div className="ml-9 p-3.5 rounded-xl bg-[#0f0f13]/95 border border-white/[0.1] space-y-2.5">
                      {msg.completedAgent.modifiedFiles &&
                        msg.completedAgent.modifiedFiles.length > 0 && (
                          <div className="flex flex-wrap items-center gap-1.5 text-[11px] font-mono text-zinc-400">
                            <span className="text-zinc-500">Geändert:</span>
                            {msg.completedAgent.modifiedFiles.map((f) => (
                              <span
                                key={f}
                                className="px-1.5 py-0.5 rounded bg-white/[0.06] border border-white/[0.1] text-white"
                              >
                                {f}
                              </span>
                            ))}
                          </div>
                        )}
                      {msg.completedAgent.createdFiles &&
                        msg.completedAgent.createdFiles.length > 0 &&
                        (!msg.completedAgent.modifiedFiles ||
                          msg.completedAgent.modifiedFiles.length === 0) && (
                          <div className="flex flex-wrap items-center gap-1.5 text-[11px] font-mono text-zinc-400">
                            <span className="text-zinc-500">Dateien:</span>
                            {msg.completedAgent.createdFiles.map((f) => (
                              <span
                                key={f}
                                className="px-1.5 py-0.5 rounded bg-white/[0.04] border border-white/[0.08] text-zinc-300"
                              >
                                {f}
                              </span>
                            ))}
                          </div>
                        )}
                      {msg.completedAgent.status === 'failed' && msg.completedAgent.summary && (
                        <div className="text-[12px] font-mono text-zinc-400 whitespace-pre-wrap break-words">
                          {msg.completedAgent.summary}
                        </div>
                      )}
                      <div className="flex flex-wrap items-center gap-2">
                        {msg.completedAgent.previewUrl && (
                          <>
                            <button
                              onClick={() =>
                                openInBrowserPane(msg.completedAgent!.previewUrl!)
                              }
                              className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-white text-black text-[12px] font-medium hover:bg-zinc-200 transition"
                            >
                              <Globe className="w-3.5 h-3.5" />
                              Ja, im In-App-Browser öffnen
                            </button>
                            <button
                              onClick={() =>
                                openExternalBrowser(
                                  msg.completedAgent!.previewUrl!,
                                  'safari'
                                )
                              }
                              className="flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg bg-white/[0.06] hover:bg-white/[0.1] border border-white/[0.08] text-[12px] text-zinc-200 transition"
                            >
                              <ExternalLink className="w-3 h-3" />
                              Safari
                            </button>
                            <button
                              onClick={() =>
                                openExternalBrowser(
                                  msg.completedAgent!.previewUrl!,
                                  'chrome'
                                )
                              }
                              className="flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg bg-white/[0.06] hover:bg-white/[0.1] border border-white/[0.08] text-[12px] text-zinc-200 transition"
                            >
                              <ExternalLink className="w-3 h-3" />
                              Chrome
                            </button>
                          </>
                        )}
                        <button
                          onClick={() => {
                            setSelectedAgentId(msg.completedAgent!.id);
                            setActiveTab('agents');
                          }}
                          className="flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg bg-white/[0.04] hover:bg-white/[0.08] border border-white/[0.08] text-[12px] text-zinc-300 transition"
                        >
                          <Terminal className="w-3 h-3" />
                          Logs ansehen
                        </button>
                      </div>
                    </div>
                  )}
                </div>
              )}
            </div>
          ))}

          {chatLoading && (
            <div className="flex items-center gap-3 text-[12.5px] text-zinc-400">
              <div className="w-2 h-2 rounded-full bg-white knight-orb animate-pulse" />
              Knight evaluiert Aufgabe...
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
                const elapsedSec = Math.max(
                  0,
                  (nowTick - new Date(a.startedAt).getTime()) / 1000
                ).toFixed(0);
                const tok = a.inputTokens + a.outputTokens;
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
                      <span>{elapsedSec}s</span>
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
            <textarea
              rows={1}
              value={input}
              onChange={(e) => setInput(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter' && !e.shiftKey) {
                  e.preventDefault();
                  handleSubmit();
                }
              }}
              placeholder="Aufgabe an Knight... (/usage, /browser, /providers)"
              className="w-full bg-transparent px-1.5 py-1 text-[13.5px] text-white placeholder:text-zinc-500 focus:outline-none resize-none max-h-36"
            />

            <div className="flex items-center justify-between gap-2 pt-0.5">
              <div className="flex items-center gap-1.5">
                <ModelPicker
                  provider={settings?.knightProvider || 'claude'}
                  model={settings?.knightModel || 'opus'}
                  reasoningEffort={settings?.knightReasoningEffort}
                  onChange={handleKnightModelChange}
                  direction="up"
                />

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
                  className={`flex items-center gap-1 px-2 py-1 rounded-lg border text-[11px] font-mono transition ${
                    settings?.autoDispatch
                      ? 'bg-white/[0.1] border-white/25 text-white knight-orb-subtle'
                      : 'bg-transparent border-transparent text-white/40 hover:text-white/75 hover:bg-white/[0.05]'
                  }`}
                >
                  <Zap className="w-3 h-3" />
                  <span>Auto</span>
                </button>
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
                  disabled={chatLoading || !input.trim()}
                  className="p-2 rounded-xl bg-white text-black hover:bg-zinc-200 disabled:opacity-30 disabled:hover:bg-white transition"
                >
                  <ArrowUp className="w-4 h-4" />
                </button>
              </div>
            </div>
          </form>
        </div>
      </div>
    </div>
  );
}
