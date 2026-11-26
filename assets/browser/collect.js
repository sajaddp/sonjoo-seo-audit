;(() => {
  const readings = Object.create(null);
  const delays = [];
  const interactions = new Map();
  Object.defineProperty(globalThis, 'seoAuditReadings', {
    value: () => ({ readings, delays, interactions }),
  });

  for (const metric of ['CLS', 'FCP', 'INP', 'LCP', 'TTFB']) {
    const observe = webVitals[`on${metric}`];
    if (typeof observe === 'function') {
      observe((sample) => { readings[metric] = sample; }, { reportAllChanges: true });
    }
  }

  const listen = (type, onEntry, options = {}) => {
    if (!PerformanceObserver.supportedEntryTypes.includes(type)) return;
    new PerformanceObserver((batch) => batch.getEntries().forEach(onEntry))
      .observe({ type, buffered: true, ...options });
  };
  listen('longtask', ({ duration, startTime }) => delays.push([startTime, duration]));
  listen('event', ({ interactionId, duration }) => {
    if (interactionId) {
      interactions.set(interactionId, Math.max(interactions.get(interactionId) ?? 0, duration));
    }
  }, { durationThreshold: 16 });
})();
