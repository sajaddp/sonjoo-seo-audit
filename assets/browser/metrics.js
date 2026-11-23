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
    return metrics;
  })()
