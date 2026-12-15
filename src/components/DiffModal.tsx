import { useEffect, useState } from 'react';
import { Check, FileDiff as FileDiffIcon, Loader2, RotateCcw, X } from 'lucide-react';
import { getAgentDiff, rollbackAgentCheckpoint } from '../lib/tauri';
import { useKnightStore } from '../store/knightStore';
import type { FileDiff } from '../types/knight';

interface DiffModalProps {
  agentId: string;
  role: string;
  projectSlug: string;
  rolledBack?: boolean;
  onClose: () => void;
}

export function DiffModal({
  agentId,
  role,
  projectSlug,
  rolledBack,
  onClose,
}: DiffModalProps) {
  const { refreshProjects } = useKnightStore();
  const [loading, setLoading] = useState(true);
  const [diffs, setDiffs] = useState<FileDiff[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [rollingBack, setRollingBack] = useState(false);
  const [confirmRollback, setConfirmRollback] = useState(false);
  const [rollbackResult, setRollbackResult] = useState<string | null>(null);

  useEffect(() => {
    let active = true;
    setLoading(true);
    getAgentDiff(agentId)
      .then((res) => {
        if (active) setDiffs(res);
      })
      .catch((err) => {
        if (active) setError(String(err));
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => {
      active = false;
    };
  }, [agentId]);

  const handleRollback = async () => {
    setRollingBack(true);
    setError(null);
    try {
      const msg = await rollbackAgentCheckpoint(agentId);
      setRollbackResult(msg);
      setConfirmRollback(false);
      await refreshProjects();
      const updated = await getAgentDiff(agentId).catch(() => []);
      setDiffs(updated);
    } catch (err) {
      setError(String(err));
    } finally {
      setRollingBack(false);
    }
  };

  return (
    <div
      onClick={onClose}
      className="fixed inset-0 z-50 bg-black/75 backdrop-blur-sm flex items-center justify-center p-6"
    >
      <div
        onClick={(e) => e.stopPropagation()}
        className="w-full max-w-4xl max-h-[84vh] rounded-2xl bg-[#0e0e12] border border-white/[0.12] flex flex-col overflow-hidden shadow-2xl"
      >
        <div className="px-4 py-3 border-b border-white/[0.08] flex items-center justify-between gap-3">
          <div className="flex items-center gap-2.5 min-w-0">
            <FileDiffIcon className="w-4 h-4 text-zinc-400 shrink-0" />
            <span className="text-[13px] font-medium text-white truncate">
              Diff &amp; Checkpoint · {role}
            </span>
            <span className="text-[11.5px] font-mono text-zinc-500">
              ~/{projectSlug}
            </span>
          </div>

          <div className="flex items-center gap-2 shrink-0">
            {rolledBack || rollbackResult ? (
              <span className="inline-flex items-center gap-1.5 px-2.5 py-1 rounded-lg bg-white/[0.07] border border-white/15 text-[11.5px] text-zinc-200">
                <Check className="w-3.5 h-3.5" />
                Zurückgerollt
              </span>
            ) : confirmRollback ? (
              <div className="flex items-center gap-1.5">
                <button
                  type="button"
                  disabled={rollingBack}
                  onClick={handleRollback}
                  className="px-2.5 py-1 rounded-lg bg-white text-black text-[11.5px] font-medium hover:bg-zinc-200 transition flex items-center gap-1.5"
                >
                  {rollingBack && <Loader2 className="w-3 h-3 animate-spin" />}
                  Ja, jetzt zurücksetzen
                </button>
                <button
                  type="button"
                  onClick={() => setConfirmRollback(false)}
                  className="px-2 py-1 rounded-lg bg-white/[0.06] text-zinc-300 text-[11.5px] hover:bg-white/[0.1] transition"
                >
                  Abbrechen
                </button>
              </div>
            ) : (
              diffs.length > 0 && (
                <button
                  type="button"
                  onClick={() => setConfirmRollback(true)}
                  className="flex items-center gap-1.5 px-2.5 py-1 rounded-lg bg-white/[0.07] hover:bg-white/[0.13] border border-white/15 text-[12px] text-white transition"
                >
                  <RotateCcw className="w-3.5 h-3.5" />
                  Rollback
                </button>
              )
            )}
            <button
              type="button"
              onClick={onClose}
              className="p-1.5 rounded-md text-zinc-500 hover:text-white hover:bg-white/[0.08] transition"
            >
              <X className="w-4 h-4" />
            </button>
          </div>
        </div>

        <div className="flex-1 overflow-y-auto p-4 space-y-4">
          {rollbackResult && (
            <div className="p-3 rounded-xl bg-white/[0.06] border border-white/15 text-[12.5px] text-zinc-200">
              {rollbackResult}
            </div>
          )}

          {error && (
            <div className="p-3 rounded-xl bg-red-500/10 border border-red-500/30 text-[12px] font-mono text-red-200">
              {error}
            </div>
          )}

          {loading ? (
            <div className="py-16 flex items-center justify-center gap-2 text-[13px] text-zinc-400">
              <Loader2 className="w-4 h-4 animate-spin" />
              Diff wird berechnet...
            </div>
          ) : diffs.length === 0 ? (
            <div className="py-16 text-center text-[13px] text-zinc-500">
              Keine Dateiänderungen gegenüber dem Checkpoint vor diesem Run.
            </div>
          ) : (
            diffs.map((file) => (
              <div
                key={file.path}
                className="rounded-xl border border-white/[0.08] bg-[#09090b] overflow-hidden"
              >
                <div className="px-3.5 py-2 bg-white/[0.03] border-b border-white/[0.07] flex items-center justify-between text-[12px] font-mono">
                  <div className="flex items-center gap-2 min-w-0">
                    <span className="px-1.5 py-0.5 rounded bg-white/[0.06] text-[10px] uppercase text-zinc-300">
                      {file.status}
                    </span>
                    <span className="text-zinc-200 truncate">{file.path}</span>
                  </div>
                  <div className="flex items-center gap-2 shrink-0 text-[11px]">
                    {file.additions > 0 && (
                      <span className="text-emerald-400">+{file.additions}</span>
                    )}
                    {file.deletions > 0 && (
                      <span className="text-rose-400">-{file.deletions}</span>
                    )}
                  </div>
                </div>
                <div className="p-2 font-mono text-[11.5px] leading-5 overflow-x-auto">
                  {file.lines.map((line, i) => (
                    <div
                      key={i}
                      className={`px-2 whitespace-pre ${
                        line.kind === 'add'
                          ? 'bg-emerald-500/10 text-emerald-200'
                          : line.kind === 'del'
                          ? 'bg-rose-500/10 text-rose-200'
                          : 'text-zinc-500'
                      }`}
                    >
                      <span className="inline-block w-4 select-none opacity-60">
                        {line.kind === 'add' ? '+' : line.kind === 'del' ? '-' : ' '}
                      </span>
                      {line.text}
                    </div>
                  ))}
                </div>
              </div>
            ))
          )}
        </div>
      </div>
    </div>
  );
}
