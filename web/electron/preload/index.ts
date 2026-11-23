import type { AuditRunArgs, AuditStartResult, AuditCompletePayload, AuditDetail, AuditSummaryDto, AppInfoIpc, DbListAuditsArgs, DbScoreTrendArgs, DomainSummary, RunError, RunState, ScoreTrendPointDto, StoredComparison } from "../shared/ipc-types.js";
export interface ElectronAPI {
  // Audit actions
  runAudit: (args: AuditRunArgs) => Promise<AuditStartResult>;
  cancelAudit: () => Promise<boolean>;
  /** The run state as it stands now, for a window that opened mid-run */
  getAuditState: () => Promise<RunState>;

  // Audit event listeners (returns unsubscribe function)
  /** Fires on every change with the whole run state */
  onAuditState: (cb: (state: RunState) => void) => () => void;
  onAuditComplete: (cb: (payload: AuditCompletePayload) => void) => () => void;
  onAuditError: (cb: (error: RunError) => void) => () => void;

  // Database queries
  listAudits: (args?: DbListAuditsArgs) => Promise<AuditSummaryDto[]>;
  getScoreTrend: (args: DbScoreTrendArgs) => Promise<ScoreTrendPointDto[]>;
  getAuditedDomains: () => Promise<string[]>;
  listDomains: () => Promise<DomainSummary[]>;
  getAuditDetail: (auditId: string) => Promise<AuditDetail | null>;
  compare: (auditId: string, against?: string) => Promise<StoredComparison | null>;
  deleteAudit: (auditId: string) => Promise<void>;
  /** Opens a save dialog; resolves with the written path, or null if cancelled */
  exportAudit: (auditId: string, format: 'html' | 'markdown' | 'json' | 'llm') => Promise<string | null>;

  // Build facts
  getAppInfo: () => Promise<AppInfoIpc>;
}
