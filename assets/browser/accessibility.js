(async () => {
  const active = [];
  for (const { tags, ruleId } of axe.getRules()) {
    if (tags.every((tag) => tag !== 'experimental' && tag !== 'deprecated')) active.push(ruleId);
  }
  const report = await axe.run({ runOnly: active, resultTypes: ['violations', 'incomplete'] });
  const summarize = issue => ({
    id: issue.id,
    impact: issue.impact ?? null,
    tags: issue.tags.filter(tag => tag.startsWith('wcag')),
    help: issue.help,
    helpUrl: issue.helpUrl,
    nodes: issue.nodes.length,
    targets: issue.nodes.slice(0, 5).map(({ target }) => [target].flat().join(' ')),
  });
  return {
    version: axe.version,
    violations: report.violations.map(summarize),
    incomplete: report.incomplete
      .filter(issue => issue.id === 'frame-tested' || issue.id === 'frame-title-unique')
      .map(summarize),
  };
})()
