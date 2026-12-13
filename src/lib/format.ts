export function formatDurationMs(ms: number, decimalUnderMinute = false): string {
  const totalSec = Math.max(0, ms / 1000);
  if (totalSec < 60) {
    return decimalUnderMinute
      ? `${totalSec.toFixed(1)}s`
      : `${Math.floor(totalSec)}s`;
  }
  const whole = Math.floor(totalSec);
  const hours = Math.floor(whole / 3600);
  const mins = Math.floor((whole % 3600) / 60);
  const secs = whole % 60;
  if (hours > 0) {
    return `${hours}h ${String(mins).padStart(2, '0')}m ${String(secs).padStart(2, '0')}s`;
  }
  return `${mins}m ${String(secs).padStart(2, '0')}s`;
}

export function formatCompactNumber(n: number): string {
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(1)}M`;
  if (n >= 1_000) return `${(n / 1_000).toFixed(1)}k`;
  return String(n);
}
