;globalThis.__webVitals=webVitals;
(() => {
    const wv = globalThis.__webVitals;
    if (!wv) return;
    const collected = {};
    window.__cwv = collected;
    const record = (metric) => {
      collected[metric.name.toLowerCase()] = metric;
    };
    const options = { reportAllChanges: true };
    const subscribe = wv;
    for (const name of ["onLCP", "onCLS", "onINP", "onFCP", "onTTFB"]) {
      try {
        subscribe[name]?.(record, options);
      } catch {
      }
    }
    const longTasks = [];
    window.__longTasks = longTasks;
    try {
      new PerformanceObserver((list) => {
        for (const entry of list.getEntries()) {
          longTasks.push({ start: entry.startTime, duration: entry.duration });
        }
      }).observe({ type: "longtask", buffered: true });
    } catch {
    }
  })();
// Real Event Timing fallback for newer Chromium versions when the pinned
// attribution collector does not publish INP. No wall-clock estimates are used.
;window.__interactionEvents=[];
try { new PerformanceObserver(list=>{for(const entry of list.getEntries()){if(entry.interactionId){window.__interactionEvents.push({id:entry.interactionId,duration:entry.duration});}}}).observe({type:'event',buffered:true,durationThreshold:16}); } catch {}
