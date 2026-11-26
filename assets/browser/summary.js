(() => {
  const samples = globalThis.seoAuditReadings?.();
  if (!samples) return {};
  const { readings, delays, interactions } = samples;
  const summary = {};
  for (const key of ['FCP', 'LCP', 'TTFB', 'INP']) {
    if (readings[key]) summary[key.toLowerCase()] = Math.round(readings[key].value);
  }
  if (readings.CLS) {
    summary.cls = Number(readings.CLS.value.toFixed(3));
  }
  const lcp = readings.LCP?.attribution?.element;
  if (lcp) summary.lcpElement = lcp;
  const shifted = readings.CLS?.attribution?.largestShiftTarget;
  if (shifted) summary.clsLargestShiftTarget = shifted;
  if (readings.FCP) {
    let blocked = 0;
    for (const [start, duration] of delays) {
      if (start + duration > readings.FCP.value) blocked += Math.max(0, duration - 50);
    }
    summary.tbt = Math.round(blocked);
  }
  if (summary.inp === undefined && interactions.size) {
    const ranked = Array.from(interactions.values()).sort((a, b) => b - a);
    const rank = Math.floor((performance.interactionCount || ranked.length) / 50);
    summary.inp = Math.round(ranked[Math.min(rank, ranked.length - 1)]);
    summary.inpSource = 'event-timing-fallback';
  }
  return summary;
})()
