import { useEffect, useMemo, useRef, useState } from 'react';
import { Check, ChevronRight, ChevronUp } from 'lucide-react';
import { useKnightStore } from '../store/knightStore';

interface ModelPickerProps {
  provider: string;
  model: string;
  reasoningEffort?: string | null;
  onChange: (provider: string, model: string, reasoningEffort?: string) => void;
  direction?: 'up' | 'down';
  compact?: boolean;
}

interface ReasoningLevel {
  effort: string;
  label: string;
  shortLabel: string;
  modelId: string;
}

interface BaseModelEntry {
  key: string;
  baseLabel: string;
  defaultModelId: string;
  levels: ReasoningLevel[];
}

interface ProviderGroup {
  id: string;
  title: string;
  kind: 'cli' | 'api';
  entries: BaseModelEntry[];
}

const EFFORT_ORDER: Record<string, number> = {
  off: 0,
  low: 1,
  medium: 2,
  high: 3,
  xhigh: 4,
  max: 5,
};

const TIER_REGEX = /\s*\((Low|Medium|High|XHigh|Max)\)\s*$/i;
const ID_TIER_REGEX = /-(low|medium|high|xhigh|max)$/i;

function formatEffortLabel(effort: string): { label: string; shortLabel: string } {
  switch (effort.toLowerCase()) {
    case 'off':
      return { label: 'Off', shortLabel: 'Off' };
    case 'low':
      return { label: 'Low', shortLabel: 'Low' };
    case 'medium':
      return { label: 'Medium', shortLabel: 'Med' };
    case 'high':
      return { label: 'High', shortLabel: 'High' };
    case 'xhigh':
      return { label: 'XHigh', shortLabel: 'XHigh' };
    case 'max':
      return { label: 'Max', shortLabel: 'Max' };
    default:
      return { label: effort, shortLabel: effort };
  }
}

function getModelReasoningLevels(providerId: string, modelId: string): ReasoningLevel[] {
  const m = modelId.toLowerCase();
  let efforts: string[] = [];

  if (providerId === 'stepfun' || providerId === 'step') {
    if (m === 'step-5') {
      efforts = ['low', 'medium', 'high', 'xhigh', 'max'];
    } else if (m.includes('step-5-preview') || m.includes('step-3.7') || m === 'step-3') {
      efforts = ['low', 'medium', 'high'];
    } else if (m.includes('step-3.5')) {
      efforts = ['low', 'high'];
    } else {
      efforts = [];
    }
  } else if (providerId === 'codex') {
    efforts = ['low', 'medium', 'high', 'xhigh'];
  } else if (providerId === 'claude' || providerId === 'openai' || providerId === 'openrouter') {
    efforts = ['low', 'medium', 'high'];
  }

  return efforts.map((eff) => {
    const { label, shortLabel } = formatEffortLabel(eff);
    return { effort: eff, label, shortLabel, modelId };
  });
}

function groupCliModels(
  cliId: string,
  rawModels: { id: string; label: string }[]
): BaseModelEntry[] {
  const map = new Map<string, BaseModelEntry>();
  const orderedKeys: string[] = [];

  for (const item of rawModels) {
    const labelMatch = item.label.match(TIER_REGEX);
    const idMatch = item.id.match(ID_TIER_REGEX);
    const matchedEffort = (labelMatch?.[1] || idMatch?.[1])?.toLowerCase();

    if (matchedEffort) {
      const baseLabel = item.label.replace(TIER_REGEX, '').trim() || item.id;
      const baseId = item.id.replace(ID_TIER_REGEX, '');
      const key = `${cliId}::${baseId}`;

      if (!map.has(key)) {
        orderedKeys.push(key);
        map.set(key, {
          key,
          baseLabel,
          defaultModelId: item.id,
          levels: [],
        });
      }
      const entry = map.get(key)!;
      const { label, shortLabel } = formatEffortLabel(matchedEffort);
      if (!entry.levels.some((l) => l.effort === matchedEffort)) {
        entry.levels.push({
          effort: matchedEffort,
          label,
          shortLabel,
          modelId: item.id,
        });
      }
      if (matchedEffort === 'medium') {
        entry.defaultModelId = item.id;
      }
    } else {
      const key = `${cliId}::${item.id}`;
      if (!map.has(key)) {
        orderedKeys.push(key);
        map.set(key, {
          key,
          baseLabel: item.label,
          defaultModelId: item.id,
          levels: getModelReasoningLevels(cliId, item.id),
        });
      }
    }
  }

  return orderedKeys.map((k) => {
    const entry = map.get(k)!;
    entry.levels.sort(
      (a, b) => (EFFORT_ORDER[a.effort] ?? 99) - (EFFORT_ORDER[b.effort] ?? 99)
    );
    return entry;
  });
}

export function ModelPicker({
  provider,
  model,
  reasoningEffort,
  onChange,
  direction = 'up',
  compact = false,
}: ModelPickerProps) {
  const { discoveredClis, apiProviders, setActiveTab } = useKnightStore();
  const [open, setOpen] = useState(false);
  const [hovered, setHovered] = useState<{ key: string; top: number } | null>(null);
  const [anchorPos, setAnchorPos] = useState<{
    left: number;
    top?: number;
    bottom?: number;
  } | null>(null);

  const rootRef = useRef<HTMLDivElement>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const panelRef = useRef<HTMLDivElement>(null);
  const closeTimerRef = useRef<number | null>(null);

  const clearHoverTimer = () => {
    if (closeTimerRef.current !== null) {
      window.clearTimeout(closeTimerRef.current);
      closeTimerRef.current = null;
    }
  };

  const scheduleHoverClear = () => {
    clearHoverTimer();
    closeTimerRef.current = window.setTimeout(() => {
      setHovered(null);
    }, 180);
  };

  useEffect(() => {
    if (!open) {
      clearHoverTimer();
      setHovered(null);
      return;
    }

    const updatePosition = () => {
      const rect = triggerRef.current?.getBoundingClientRect();
      if (!rect) return;
      // Reserve space for 256px dropdown + 8px gap + 256px right-side slider flyout
      const maxLeft = Math.max(12, window.innerWidth - 536);
      const left = Math.min(rect.left, maxLeft);

      if (direction === 'up') {
        setAnchorPos({
          left,
          bottom: window.innerHeight - rect.top + 8,
        });
      } else {
        const spaceBelow = window.innerHeight - rect.bottom - 16;
        if (spaceBelow < 260 && rect.top > 280) {
          setAnchorPos({
            left,
            bottom: window.innerHeight - rect.top + 8,
          });
        } else {
          setAnchorPos({
            left,
            top: rect.bottom + 8,
          });
        }
      }
    };

    updatePosition();

    const onDown = (e: MouseEvent) => {
      if (rootRef.current && !rootRef.current.contains(e.target as Node)) {
        setOpen(false);
      }
    };
    window.addEventListener('mousedown', onDown);
    window.addEventListener('resize', updatePosition);
    window.addEventListener('scroll', updatePosition, true);
    return () => {
      window.removeEventListener('mousedown', onDown);
      window.removeEventListener('resize', updatePosition);
      window.removeEventListener('scroll', updatePosition, true);
      clearHoverTimer();
    };
  }, [open, direction]);

  const groups = useMemo<ProviderGroup[]>(() => {
    const out: ProviderGroup[] = [];

    for (const cli of discoveredClis) {
      if (!cli.available) continue;
      const raw =
        cli.models && cli.models.length > 0
          ? cli.models
          : cli.defaultModels.map((m) => ({ id: m, label: m }));
      const entries = groupCliModels(cli.id, raw);
      if (entries.length > 0) {
        out.push({
          id: cli.id,
          title: cli.name,
          kind: 'cli',
          entries,
        });
      }
    }

    for (const p of apiProviders) {
      if (!p.enabled || !p.apiKey.trim()) continue;
      if (p.models.length > 0) {
        out.push({
          id: p.id,
          title: p.name,
          kind: 'api',
          entries: p.models.map((m) => ({
            key: `${p.id}::${m}`,
            baseLabel: m,
            defaultModelId: m,
            levels: getModelReasoningLevels(p.id, m),
          })),
        });
      }
    }

    return out;
  }, [discoveredClis, apiProviders]);

  const activeInfo = useMemo(() => {
    const group = groups.find((g) => g.id === provider);
    let matchedEntry: BaseModelEntry | undefined;
    let matchedLevel: ReasoningLevel | undefined;

    if (group) {
      for (const entry of group.entries) {
        const lvl = entry.levels.find((l) => l.modelId === model);
        if (lvl && entry.levels.some((l) => l.modelId !== model)) {
          matchedEntry = entry;
          matchedLevel = lvl;
          break;
        }
        if (entry.defaultModelId === model) {
          matchedEntry = entry;
          const eff = (reasoningEffort || 'medium').toLowerCase();
          matchedLevel =
            entry.levels.find((l) => l.effort === eff) ||
            entry.levels.find((l) => l.effort === 'medium') ||
            entry.levels[0];
          break;
        }
      }
    }

    return {
      baseLabel: matchedEntry?.baseLabel || model,
      effortLabel: matchedLevel?.label || null,
    };
  }, [groups, provider, model, reasoningEffort]);

  const hoveredContext = useMemo(() => {
    if (!hovered) return null;
    for (const g of groups) {
      const entry = g.entries.find((e) => e.key === hovered.key);
      if (entry && entry.levels.length > 0) {
        return { group: g, entry, top: hovered.top };
      }
    }
    return null;
  }, [groups, hovered]);

  const isEntrySelected = (groupId: string, entry: BaseModelEntry) => {
    if (provider !== groupId) return false;
    return (
      entry.defaultModelId === model ||
      entry.levels.some((l) => l.modelId === model)
    );
  };

  const getCurrentLevelForEntry = (groupId: string, entry: BaseModelEntry) => {
    if (entry.levels.length === 0) return null;
    if (provider === groupId) {
      const byModelId = entry.levels.find(
        (l) => l.modelId === model && entry.levels.some((x) => x.modelId !== l.modelId)
      );
      if (byModelId) return byModelId;
      if (entry.defaultModelId === model) {
        const eff = (reasoningEffort || 'medium').toLowerCase();
        return (
          entry.levels.find((l) => l.effort === eff) ||
          entry.levels.find((l) => l.effort === 'medium') ||
          entry.levels[0]
        );
      }
    }
    return (
      entry.levels.find((l) => l.effort === 'medium') ||
      entry.levels[Math.floor(entry.levels.length / 2)] ||
      entry.levels[0]
    );
  };

  const handleRowHover = (
    key: string,
    hasLevels: boolean,
    el: HTMLButtonElement
  ) => {
    clearHoverTimer();
    if (!hasLevels) {
      setHovered(null);
      return;
    }
    const panelRect = panelRef.current?.getBoundingClientRect();
    const rowRect = el.getBoundingClientRect();
    if (panelRect) {
      const rawTop = rowRect.top - panelRect.top - 8;
      const maxTop = Math.max(0, panelRect.height - 116);
      setHovered({
        key,
        top: Math.max(0, Math.min(rawTop, maxTop)),
      });
    } else {
      setHovered({ key, top: 0 });
    }
  };

  return (
    <div ref={rootRef} className="relative">
      {/* Clean Flat Ghost Trigger */}
      <button
        ref={triggerRef}
        type="button"
        onClick={() => setOpen((o) => !o)}
        className={`flex items-center gap-1.5 rounded-lg hover:bg-white/[0.06] transition ${
          compact ? 'px-2 py-1 text-[11.5px]' : 'px-2.5 py-1.5 text-[12px]'
        }`}
      >
        <span className="font-medium text-white truncate max-w-[180px]">
          {activeInfo.baseLabel}
        </span>
        {activeInfo.effortLabel && (
          <span className="text-white/45 font-normal">· {activeInfo.effortLabel}</span>
        )}
        <ChevronUp
          className={`w-3 h-3 text-white/40 transition-transform ${
            direction === 'down'
              ? open
                ? ''
                : 'rotate-180'
              : open
              ? 'rotate-180'
              : ''
          }`}
        />
      </button>

      {open && anchorPos && (
        <div
          onMouseLeave={scheduleHoverClear}
          onMouseEnter={clearHoverTimer}
          style={{
            left: anchorPos.left,
            top: anchorPos.top,
            bottom: anchorPos.bottom,
          }}
          className="fixed z-50"
        >
          <div ref={panelRef} className="relative">
            {/* Main Monochrome Model List */}
            <div className="w-64 rounded-xl bg-[#0c0c0e]/95 backdrop-blur-xl border border-white/[0.09] shadow-2xl overflow-hidden">
              <div className="max-h-80 overflow-y-auto p-1.5 space-y-2.5">
                {groups.length === 0 ? (
                  <div className="px-3 py-4 text-center text-[12px] text-white/45">
                    Keine CLIs oder API-Keys aktiv.
                  </div>
                ) : (
                  groups.map((group) => (
                    <div key={group.id} className="space-y-0.5">
                      <div className="px-2.5 pt-1 pb-0.5 flex items-center justify-between text-[10.5px] uppercase tracking-[0.08em] text-white/40">
                        <span>{group.title}</span>
                        <span className="font-mono text-[10px]">
                          {group.kind === 'cli' ? 'CLI' : 'API'}
                        </span>
                      </div>

                      {group.entries.map((entry) => {
                        const selected = isEntrySelected(group.id, entry);
                        const hasLevels = entry.levels.length > 0;
                        const currentLvl = getCurrentLevelForEntry(group.id, entry);
                        const isHovered = hovered?.key === entry.key;

                        return (
                          <button
                            key={entry.key}
                            type="button"
                            onMouseEnter={(e) =>
                              handleRowHover(entry.key, hasLevels, e.currentTarget)
                            }
                            onClick={() => {
                              onChange(
                                group.id,
                                currentLvl?.modelId || entry.defaultModelId,
                                currentLvl?.effort
                              );
                              setOpen(false);
                            }}
                            className={`w-full text-left px-2.5 py-1.5 rounded-lg text-[12.5px] flex items-center justify-between gap-2 transition ${
                              selected
                                ? 'bg-white/[0.08] text-white'
                                : isHovered
                                ? 'bg-white/[0.05] text-white'
                                : 'text-white/75 hover:bg-white/[0.05] hover:text-white'
                            }`}
                          >
                            <span className="truncate">{entry.baseLabel}</span>
                            <span className="flex items-center gap-1.5 shrink-0">
                              {selected && currentLvl && (
                                <span className="text-[11px] text-white/45">
                                  {currentLvl.shortLabel}
                                </span>
                              )}
                              {selected && <Check className="w-3.5 h-3.5 text-white" />}
                              {hasLevels && (
                                <ChevronRight className="w-3 h-3 text-white/35" />
                              )}
                            </span>
                          </button>
                        );
                      })}
                    </div>
                  ))
                )}
              </div>

              <div className="border-t border-white/[0.08] p-1.5">
                <button
                  type="button"
                  onMouseEnter={() => {
                    clearHoverTimer();
                    setHovered(null);
                  }}
                  onClick={() => {
                    setOpen(false);
                    setActiveTab('providers');
                  }}
                  className="w-full text-left px-2.5 py-1.5 rounded-lg text-[11.5px] text-white/45 hover:text-white hover:bg-white/[0.05] transition"
                >
                  API-Keys & Provider verwalten →
                </button>
              </div>
            </div>

            {/* Thinking Slider Flyout — ALWAYS to the right, aligned with hovered row */}
            {hoveredContext && (
              <div
                onMouseEnter={clearHoverTimer}
                style={{ top: hoveredContext.top }}
                className="absolute left-full pl-2 z-50"
              >
                <div className="w-64 rounded-xl bg-[#0c0c0e]/95 backdrop-blur-xl border border-white/[0.09] shadow-2xl p-4 space-y-3.5">
                  <div className="flex items-center justify-between gap-2">
                    <span className="text-[12px] font-medium text-white truncate">
                      {hoveredContext.entry.baseLabel}
                    </span>
                    <span className="text-[11px] font-mono text-white/60 shrink-0">
                      {
                        (
                          getCurrentLevelForEntry(
                            hoveredContext.group.id,
                            hoveredContext.entry
                          ) || hoveredContext.entry.levels[0]
                        ).label
                      }
                    </span>
                  </div>

                  {(() => {
                    const levels = hoveredContext.entry.levels;
                    const activeLvl =
                      getCurrentLevelForEntry(
                        hoveredContext.group.id,
                        hoveredContext.entry
                      ) || levels[0];
                    const activeIdx = Math.max(
                      0,
                      levels.findIndex((l) => l.effort === activeLvl.effort)
                    );

                    return (
                      <div className="space-y-3">
                        <input
                          type="range"
                          min={0}
                          max={levels.length - 1}
                          step={1}
                          value={activeIdx}
                          onChange={(e) => {
                            const idx = Number(e.target.value);
                            const chosen = levels[idx];
                            if (chosen) {
                              onChange(
                                hoveredContext.group.id,
                                chosen.modelId,
                                chosen.effort
                              );
                            }
                          }}
                          className="knight-slider"
                        />

                        <div className="flex items-center justify-between gap-1">
                          {levels.map((lvl) => {
                            const active =
                              isEntrySelected(
                                hoveredContext.group.id,
                                hoveredContext.entry
                              ) && lvl.effort === activeLvl.effort;
                            return (
                              <button
                                key={lvl.effort}
                                type="button"
                                onClick={() => {
                                  onChange(
                                    hoveredContext.group.id,
                                    lvl.modelId,
                                    lvl.effort
                                  );
                                }}
                                className={`px-1 py-0.5 text-[11px] font-mono transition ${
                                  active
                                    ? 'text-white font-semibold'
                                    : 'text-white/40 hover:text-white/80'
                                }`}
                              >
                                {lvl.shortLabel}
                              </button>
                            );
                          })}
                        </div>
                      </div>
                    );
                  })()}
                </div>
              </div>
            )}
          </div>
        </div>
      )}
    </div>
  );
}
