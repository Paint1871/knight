import { Bot, FileDiff, Globe, Play, Square, Terminal } from 'lucide-react';
import { useState } from 'react';
import { formatCompactNumber, formatDurationMs } from '../lib/format';
import { useKnightStore } from '../store/knightStore';
import { DiffModal } from './DiffModal';

export function AgentPanel() {
  const {
    agents,
    selectedAgentId,
    setSelectedAgentId,
    cancelAgent,
    openInBrowserPane,
    dispatchTask,
    settings,
    nowTick,
  } = useKnightStore();

  const [quickRole, setQuickRole] = useState('Builder Agent');
  const [quickSlug, setQuickSlug] = useState('demo-site');
  const [quickPrompt, setQuickPrompt] = useState('');
  const [diffOpen, setDiffOpen] = useState(false);

  const activeAgent =
    agents.find((a) => a.id === selectedAgentId) || agents[0] || null;

  const handleManualDispatch = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!quickPrompt.trim()) return;
    await dispatchTask({
      role: quickRole.trim() || 'Sub-Agent',
      projectSlug: quickSlug.trim() || 'workspace-task',
      prompt: quickPrompt.trim(),
      provider: settings?.defaultAgentProvider,
      model: settings?.defaultAgentModel,
      reasoningEffort: settings?.defaultAgentReasoningEffort || undefined,
    });
    setQuickPrompt('');
  };

  return (
    <div className="h-full flex flex-col overflow-hidden">
      <header
        data-tauri-drag-region
        className="h-12 px-6 border-b border-white/[0.08] flex items-center justify-between shrink-0"
      >
        <h1 className="text-[14px] font-medium text-white">Sub-Agents & Live Logs</h1>
        <span className="text-[12px] font-mono text-zinc-500">
          {agents.length} total runs
        </span>
      </header>

      <div className="flex-1 min-h-0 grid grid-cols-1 lg:grid-cols-12">
        {/* Left column: Quick Dispatch + Agent List */}
        <div className="lg:col-span-5 border-r border-white/[0.08] flex flex-col min-h-0">
          <form
            onSubmit={handleManualDispatch}
            className="p-4 border-b border-white/[0.08] space-y-2.5 bg-[#0b0b0e]"
          >
            <div className="text-[11px] uppercase tracking-[0.08em] text-zinc-500 font-medium">
              Direkt-Task an Sub-Agent
            </div>
            <div className="grid grid-cols-2 gap-2">
              <input
                value={quickRole}
                onChange={(e) => setQuickRole(e.target.value)}
                placeholder="Rolle (z.B. Frontend)"
                className="px-2.5 py-1.5 rounded-lg bg-[#141419] border border-white/[0.08] text-[12px] text-zinc-200 focus:outline-none focus:border-white/25"
              />
              <input
                value={quickSlug}
                onChange={(e) => setQuickSlug(e.target.value)}
                placeholder="Projekt-Ordner"
                className="px-2.5 py-1.5 rounded-lg bg-[#141419] border border-white/[0.08] text-[12px] font-mono text-zinc-200 focus:outline-none focus:border-white/25"
              />
            </div>
            <div className="flex gap-2">
              <input
                value={quickPrompt}
                onChange={(e) => setQuickPrompt(e.target.value)}
                placeholder="Aufgabe für Sub-Agent..."
                className="flex-1 px-2.5 py-1.5 rounded-lg bg-[#141419] border border-white/[0.08] text-[12.5px] text-zinc-200 focus:outline-none focus:border-white/25"
              />
              <button
                type="submit"
                className="px-3 py-1.5 rounded-lg bg-white text-black text-[12px] font-medium hover:bg-zinc-200 transition flex items-center gap-1.5 shrink-0"
              >
                <Play className="w-3 h-3" />
                Start
              </button>
            </div>
          </form>

          <div className="flex-1 overflow-y-auto p-3 space-y-2">
            {agents.length === 0 ? (
              <div className="p-6 text-center text-[12.5px] text-zinc-500">
                Noch keine Sub-Agents gestartet.
              </div>
            ) : (
              agents.map((a) => {
                const selected = activeAgent?.id === a.id;
                const isRunning = a.status === 'running' || a.status === 'queued';
                const elapsedMs = isRunning
                  ? Math.max(0, nowTick - new Date(a.startedAt).getTime())
                  : a.durationMs;

                return (
                  <button
                    key={a.id}
                    onClick={() => setSelectedAgentId(a.id)}
                    className={`w-full text-left p-3 rounded-xl border transition ${
                      selected
                        ? 'bg-white/[0.07] border-white/20'
                        : 'bg-[#0f0f13] border-white/[0.07] hover:border-white/15'
                    }`}
                  >
                    <div className="flex items-center justify-between">
                      <div className="flex items-center gap-2 min-w-0">
                        <span
                          className={`w-2 h-2 rounded-full shrink-0 ${
                            isRunning
                              ? 'bg-white knight-orb animate-pulse'
                              : a.status === 'completed'
                              ? 'bg-zinc-300'
                              : 'bg-zinc-600'
                          }`}
                        />
                        <span className="text-[13px] font-medium text-white truncate">
                          {a.role}
                        </span>
                      </div>
                      <span className="text-[11px] font-mono text-zinc-400">
                        {formatDurationMs(elapsedMs, true)}
                      </span>
                    </div>
                    <div className="mt-1.5 flex items-center justify-between text-[11.5px] text-zinc-500 font-mono">
                      <span>
                        {a.provider} · {a.model}
                      </span>
                      <span>{a.projectSlug}</span>
                    </div>
                  </button>
                );
              })
            )}
          </div>
        </div>

        {/* Right column: Live Log Inspector */}
        <div className="lg:col-span-7 flex flex-col min-h-0 bg-[#09090b]">
          {activeAgent ? (
            <>
              <div className="p-4 border-b border-white/[0.08] flex items-center justify-between gap-3">
                <div className="min-w-0">
                  <div className="flex items-center gap-2">
                    <Bot className="w-4 h-4 text-zinc-300" />
                    <span className="text-[13.5px] font-medium text-white truncate">
                      {activeAgent.role}
                    </span>
                    <span className="px-2 py-0.5 rounded-full text-[11px] font-mono border border-white/10 bg-white/[0.04] text-zinc-300">
                      {activeAgent.status}
                    </span>
                  </div>
                  <div className="text-[11.5px] text-zinc-500 font-mono mt-1 truncate">
                    {activeAgent.projectDir}
                    {(activeAgent.inputTokens > 0 ||
                      activeAgent.outputTokens > 0 ||
                      (activeAgent.cachedTokens ?? 0) > 0) && (
                      <span className="ml-2 text-zinc-400">
                        · {(activeAgent.inputTokens + activeAgent.outputTokens).toLocaleString()} tok
                        {(activeAgent.cachedTokens ?? 0) > 0 &&
                          ` · ${formatCompactNumber(activeAgent.cachedTokens!)} cached`}
                      </span>
                    )}
                  </div>
                  {activeAgent.currentActivity && (
                    <div className="text-[11.5px] font-mono text-white/75 mt-1 truncate">
                      {activeAgent.currentActivity}
                    </div>
                  )}
                  {activeAgent.modifiedFiles && activeAgent.modifiedFiles.length > 0 && (
                    <div className="flex flex-wrap gap-1 mt-2">
                      {activeAgent.modifiedFiles.map((f) => (
                        <span
                          key={f}
                          className="px-1.5 py-0.5 rounded bg-white/[0.05] border border-white/[0.08] text-[10.5px] font-mono text-zinc-300"
                        >
                          {f}
                        </span>
                      ))}
                    </div>
                  )}
                </div>

                <div className="flex items-center gap-2 shrink-0">
                  {(activeAgent.status === 'running' ||
                    activeAgent.status === 'queued') && (
                    <button
                      onClick={() => cancelAgent(activeAgent.id)}
                      className="flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg border border-white/15 bg-white/[0.05] hover:bg-white/[0.1] text-[12px] text-zinc-200 transition"
                    >
                      <Square className="w-3 h-3" />
                      Stop
                    </button>
                  )}
                  {activeAgent.checkpointId &&
                    activeAgent.status !== 'running' &&
                    activeAgent.status !== 'queued' && (
                      <button
                        type="button"
                        onClick={() => setDiffOpen(true)}
                        className="flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg border border-white/15 bg-white/[0.05] hover:bg-white/[0.1] text-[12px] text-zinc-200 transition"
                      >
                        <FileDiff className="w-3.5 h-3.5" />
                        Diff &amp; Rollback
                      </button>
                    )}
                  {activeAgent.previewUrl && (
                    <button
                      onClick={() => openInBrowserPane(activeAgent.previewUrl!)}
                      className="flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg bg-white text-black text-[12px] font-medium hover:bg-zinc-200 transition"
                    >
                      <Globe className="w-3.5 h-3.5" />
                      Im Browser ansehen
                    </button>
                  )}
                </div>
              </div>

              <div className="flex-1 overflow-y-auto p-4 font-mono text-[12px] leading-relaxed text-zinc-300 space-y-1">
                <div className="flex items-center gap-1.5 text-zinc-500 text-[11px] uppercase tracking-[0.07em] mb-2">
                  <Terminal className="w-3.5 h-3.5" />
                  Stream Output
                </div>
                {activeAgent.logs.map((line, idx) => (
                  <div key={idx} className="whitespace-pre-wrap break-words">
                    {line}
                  </div>
                ))}
              </div>
            </>
          ) : (
            <div className="h-full flex items-center justify-center text-[13px] text-zinc-500">
              Wähle links einen Sub-Agent aus, um Logs und Output zu sehen.
            </div>
          )}
        </div>
      </div>
      {diffOpen && activeAgent && (
        <DiffModal
          agentId={activeAgent.id}
          role={activeAgent.role}
          projectSlug={activeAgent.projectSlug}
          rolledBack={activeAgent.rolledBack}
          onClose={() => setDiffOpen(false)}
        />
      )}
    </div>
  );
}
