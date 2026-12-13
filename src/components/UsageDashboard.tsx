import { useMemo, useState } from 'react';
import {
  Activity,
  Clock,
  Coins,
  ExternalLink,
  Gauge,
  Layers,
  Trash2,
} from 'lucide-react';
import { formatCompactNumber, formatDurationMs } from '../lib/format';
import { useKnightStore } from '../store/knightStore';

type CategoryFilter = 'all' | 'agent' | 'knight';

export function UsageDashboard() {
  const { usage, openLiveUsagePage, deleteUsageEntry, clearUsage } = useKnightStore();
  const [categoryFilter, setCategoryFilter] = useState<CategoryFilter>('all');
  const [projectFilter, setProjectFilter] = useState<string>('all');

  const allEntries = usage?.entries ?? [];

  const projectSlugs = useMemo(() => {
    const set = new Set<string>();
    for (const e of allEntries) {
      if (e.projectSlug) set.add(e.projectSlug);
    }
    return Array.from(set).sort();
  }, [allEntries]);

  const filteredEntries = useMemo(() => {
    return allEntries
      .filter((e) => {
        const cat =
          e.category || (e.label.startsWith('Knight:') ? 'knight' : 'agent');
        if (categoryFilter !== 'all' && cat !== categoryFilter) return false;
        if (projectFilter !== 'all' && (e.projectSlug || '') !== projectFilter)
          return false;
        return true;
      })
      .slice()
      .reverse();
  }, [allEntries, categoryFilter, projectFilter]);

  const stats = useMemo(() => {
    const totalIn = filteredEntries.reduce((s, e) => s + e.inputTokens, 0);
    const totalCached = filteredEntries.reduce((s, e) => s + (e.cachedTokens || 0), 0);
    const totalOut = filteredEntries.reduce((s, e) => s + e.outputTokens, 0);
    const totalMs = filteredEntries.reduce((s, e) => s + e.durationMs, 0);
    const totalCost = filteredEntries.reduce((s, e) => s + e.estimatedCostUsd, 0);

    const speedRows = filteredEntries.filter(
      (e) => e.outputTokens > 0 && e.durationMs > 0
    );
    const spOut = speedRows.reduce((s, e) => s + e.outputTokens, 0);
    const spMs = speedRows.reduce((s, e) => s + e.durationMs, 0);
    const avgTps = spMs > 0 ? spOut / (spMs / 1000) : 0;

    return {
      totalTokens: totalIn + totalOut,
      totalIn,
      totalCached,
      totalOut,
      totalCost,
      totalDurationLabel: formatDurationMs(totalMs, true),
      avgTps,
    };
  }, [filteredEntries]);

  const handleClearFiltered = async () => {
    await clearUsage(
      categoryFilter === 'all' ? undefined : categoryFilter,
      projectFilter === 'all' ? undefined : projectFilter
    );
  };

  return (
    <div className="h-full flex flex-col overflow-hidden">
      <header
        data-tauri-drag-region
        className="h-12 px-6 border-b border-white/[0.08] flex items-center justify-between gap-3 shrink-0"
      >
        <h1 className="text-[14px] font-medium text-white">Usage & Cost Counter</h1>
        <button
          onClick={() => openLiveUsagePage()}
          className="flex items-center gap-2 px-3 py-1.5 rounded-lg bg-white text-black text-[12px] font-medium hover:bg-zinc-200 transition"
        >
          <ExternalLink className="w-3.5 h-3.5" />
          Live HTML-Counter öffnen (1s Sync)
        </button>
      </header>

      <div className="flex-1 overflow-y-auto p-6 space-y-5">
        {/* Filter & Reset Toolbar */}
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="flex flex-wrap items-center gap-2">
            <div className="inline-flex rounded-lg bg-[#0f0f13] border border-white/[0.08] p-0.5">
              {(
                [
                  { id: 'all', label: 'Alle' },
                  { id: 'agent', label: 'Sub-Agents' },
                  { id: 'knight', label: 'Knight' },
                ] as const
              ).map((tab) => (
                <button
                  key={tab.id}
                  type="button"
                  onClick={() => setCategoryFilter(tab.id)}
                  className={`px-3 py-1 rounded-md text-[12px] transition ${
                    categoryFilter === tab.id
                      ? 'bg-white/[0.1] text-white font-medium'
                      : 'text-zinc-400 hover:text-white'
                  }`}
                >
                  {tab.label}
                </button>
              ))}
            </div>

            <select
              value={projectFilter}
              onChange={(e) => setProjectFilter(e.target.value)}
              className="px-3 py-1.5 rounded-lg bg-[#0f0f13] border border-white/[0.08] text-[12px] font-mono text-zinc-200 focus:outline-none focus:border-white/25"
            >
              <option value="all">Alle Projekte</option>
              {projectSlugs.map((slug) => (
                <option key={slug} value={slug}>
                  {slug}
                </option>
              ))}
            </select>
          </div>

          {filteredEntries.length > 0 && (
            <button
              type="button"
              onClick={handleClearFiltered}
              className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-white/[0.04] hover:bg-white/[0.09] border border-white/[0.08] text-[12px] text-zinc-300 hover:text-white transition"
            >
              <Trash2 className="w-3.5 h-3.5" />
              <span>
                {categoryFilter === 'all' && projectFilter === 'all'
                  ? 'Alles zurücksetzen'
                  : 'Auswahl löschen'}
              </span>
            </button>
          )}
        </div>

        {/* KPI Cards */}
        <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-5 gap-3">
          <div className="p-4 rounded-xl bg-[#0f0f13] border border-white/[0.08]">
            <div className="flex items-center justify-between text-[11px] uppercase tracking-[0.08em] text-zinc-500">
              <span>Total Tokens</span>
              <Layers className="w-3.5 h-3.5" />
            </div>
            <div className="text-2xl font-semibold font-mono text-white mt-2">
              {stats.totalTokens.toLocaleString('en-US')}
            </div>
            <div className="text-[11px] text-zinc-500 font-mono mt-1">
              {stats.totalIn.toLocaleString('en-US')} in / {stats.totalOut.toLocaleString('en-US')} out
              {stats.totalCached > 0 && ` · ${formatCompactNumber(stats.totalCached)} cached`}
            </div>
          </div>

          <div className="p-4 rounded-xl bg-[#0f0f13] border border-white/[0.08]">
            <div className="flex items-center justify-between text-[11px] uppercase tracking-[0.08em] text-zinc-500">
              <span>Est. API Cost</span>
              <Coins className="w-3.5 h-3.5" />
            </div>
            <div className="text-2xl font-semibold font-mono text-white mt-2">
              ${stats.totalCost.toFixed(4)}
            </div>
            <div className="text-[11px] text-zinc-500 mt-1">
              API-Gegenwert (gefiltert)
            </div>
          </div>

          <div className="p-4 rounded-xl bg-[#0f0f13] border border-white/[0.08]">
            <div className="flex items-center justify-between text-[11px] uppercase tracking-[0.08em] text-zinc-500">
              <span>Cumulative Time</span>
              <Clock className="w-3.5 h-3.5" />
            </div>
            <div className="text-2xl font-semibold font-mono text-white mt-2">
              {stats.totalDurationLabel}
            </div>
            <div className="text-[11px] text-zinc-500 mt-1">
              {filteredEntries.length} Einträge
            </div>
          </div>

          <div className="p-4 rounded-xl bg-[#0f0f13] border border-white/[0.08]">
            <div className="flex items-center justify-between text-[11px] uppercase tracking-[0.08em] text-zinc-500">
              <span>Speed</span>
              <Gauge className="w-3.5 h-3.5" />
            </div>
            <div className="text-2xl font-semibold font-mono text-white mt-2">
              {stats.avgTps.toFixed(1)} <span className="text-sm text-zinc-400">tok/s</span>
            </div>
            <div className="text-[11px] text-zinc-500 mt-1">
              Durchschnittliche Output-Rate
            </div>
          </div>

          <div className="p-4 rounded-xl bg-[#0f0f13] border border-white/[0.08]">
            <div className="flex items-center justify-between text-[11px] uppercase tracking-[0.08em] text-zinc-500">
              <span>Active Tasks</span>
              <Activity className="w-3.5 h-3.5" />
            </div>
            <div className="text-2xl font-semibold font-mono text-white mt-2">
              {usage?.activeCount ?? 0}
            </div>
            <div className="text-[11px] text-zinc-500 mt-1">
              Updates in real-time
            </div>
          </div>
        </div>

        {/* Ledger Table */}
        <div className="rounded-xl bg-[#0f0f13] border border-white/[0.08] overflow-hidden">
          <div className="px-4 py-3 border-b border-white/[0.08] flex items-center justify-between">
            <span className="text-[12.5px] font-medium text-zinc-200">
              Task & Orchestration Ledger
            </span>
            <span className="text-[11px] text-zinc-500 font-mono">
              ~/Knight Projects/_knight/usage.json
            </span>
          </div>

          <div className="overflow-x-auto">
            <table className="w-full text-left border-collapse text-[12.5px]">
              <thead>
                <tr className="border-b border-white/[0.08] text-[11px] uppercase tracking-[0.06em] text-zinc-500">
                  <th className="py-2.5 px-4 font-medium">Aufgabe</th>
                  <th className="py-2.5 px-4 font-medium">Provider</th>
                  <th className="py-2.5 px-4 font-medium">Model</th>
                  <th className="py-2.5 px-4 font-medium">Tokens (In / Out)</th>
                  <th className="py-2.5 px-4 font-medium">Speed</th>
                  <th className="py-2.5 px-4 font-medium">Dauer</th>
                  <th className="py-2.5 px-4 font-medium">API-Wert</th>
                  <th className="py-2.5 px-4 font-medium">Status</th>
                  <th className="py-2.5 px-3 font-medium"></th>
                </tr>
              </thead>
              <tbody>
                {filteredEntries.length === 0 ? (
                  <tr>
                    <td colSpan={9} className="py-8 px-4 text-center text-zinc-500">
                      Keine passenden Einträge vorhanden.
                    </td>
                  </tr>
                ) : (
                  filteredEntries.map((entry) => (
                    <tr
                      key={entry.id}
                      className="border-b border-white/[0.05] last:border-b-0 hover:bg-white/[0.02]"
                    >
                      <td className="py-2.5 px-4 text-zinc-200 max-w-[260px] truncate">
                        {entry.label}
                      </td>
                      <td className="py-2.5 px-4 font-mono text-zinc-400">{entry.provider}</td>
                      <td className="py-2.5 px-4 font-mono text-zinc-300">{entry.model}</td>
                      <td className="py-2.5 px-4 font-mono text-zinc-300">
                        {entry.inputTokens.toLocaleString()} / {entry.outputTokens.toLocaleString()}
                        {(entry.cachedTokens || 0) > 0 && (
                          <span className="ml-1.5 text-[10.5px] text-zinc-500">
                            (+{formatCompactNumber(entry.cachedTokens!)} cached)
                          </span>
                        )}
                      </td>
                      <td className="py-2.5 px-4 font-mono text-zinc-300">
                        {entry.tokensPerSecond > 0 ? `${entry.tokensPerSecond.toFixed(1)} tok/s` : '—'}
                      </td>
                      <td className="py-2.5 px-4 font-mono text-zinc-400">
                        {formatDurationMs(entry.durationMs, true)}
                      </td>
                      <td className="py-2.5 px-4 font-mono text-zinc-200">
                        ${entry.estimatedCostUsd.toFixed(4)}
                      </td>
                      <td className="py-2.5 px-4">
                        <span className="px-2 py-0.5 rounded-full text-[11px] border border-white/10 bg-white/[0.04] text-zinc-300">
                          {entry.status}
                        </span>
                      </td>
                      <td className="py-2.5 px-3 text-right">
                        <button
                          type="button"
                          onClick={() => deleteUsageEntry(entry.id)}
                          title="Eintrag löschen"
                          className="p-1 rounded text-zinc-500 hover:text-white hover:bg-white/[0.07] transition"
                        >
                          <Trash2 className="w-3.5 h-3.5" />
                        </button>
                      </td>
                    </tr>
                  ))
                )}
              </tbody>
            </table>
          </div>
        </div>
      </div>
    </div>
  );
}
