(() => {
    const collected = window.__cwv;
    if (!collected) return {};
    const metrics = {};
    const round = (value) => Math.round(value);
    if (collected.lcp) {
      metrics.lcp = round(collected.lcp.value);
      const element = collected.lcp.attribution?.element;
      if (element) metrics.lcpElement = element;
    }
    if (collected.fcp) metrics.fcp = round(collected.fcp.value);
    if (collected.ttfb) metrics.ttfb = round(collected.ttfb.value);
    if (collected.cls) {
      metrics.cls = Math.round(collected.cls.value * 1e3) / 1e3;
      const target = collected.cls.attribution?.largestShiftTarget;
      if (target) metrics.clsLargestShiftTarget = target;
    }
    if (collected.inp) metrics.inp = round(collected.inp.value);
    const longTasks = window.__longTasks;
    if (longTasks && metrics.fcp !== void 0) {
      const fcp = metrics.fcp;
      const blocking = longTasks.filter((task) => task.start + task.duration > fcp).reduce((total, task) => total + Math.max(0, task.duration - 50), 0);
      metrics.tbt = round(blocking);
    }
    if (metrics.inp === undefined) {
      const interactions = new Map();
      for (const entry of window.__interactionEvents || []) {
        if (entry.id) interactions.set(entry.id, Math.max(interactions.get(entry.id) || 0, entry.duration));
      }
      const measured = Array.from(interactions.values()).sort((a,b)=>b-a);
      if (measured.length) {
        const count = performance.interactionCount || measured.length;
        metrics.inp = Math.round(measured[Math.min(measured.length-1, Math.floor(count/50))]);
        window.__inpMetricSource = 'event-timing-fallback';
      }
    }
    return metrics;
  })()
