export interface CosimPccTemplate {
  microgrid: string
  distributionBus: string
  microgridBus: string
  zbR: number
  zbX: number
}

export interface CosimTemplate {
  caseId: string
  study: string
  variant: string | null
  networks: string[]
  microgrids: string[]
  tickCount: number | null
  stepS: number | null
  pccDefaults: CosimPccTemplate[]
}

export interface CosimFederate {
  federateId: string
  role: string
  modelVersionId: number | null
  modelContentHash: string | null
}

export interface CosimDataBinding {
  inputName: string
  resourceId: string
  contentHash: string | null
}

export interface CosimStructBinding {
  inputName: string
  schemaRef: string
  values: Record<string, unknown>
}

export interface CosimPcc {
  pccId: string
  fromFederate: string
  toFederate: string
  distributionBus: string
  microgridBus: string
  zbR: number
  zbX: number
}

export interface CosimStudyConfig {
  engineKind: string
  templateCaseId: string
  snapshotId: string
  federates: CosimFederate[]
  dataBindings: CosimDataBinding[]
  structs: CosimStructBinding[]
  pccs: CosimPcc[]
  resultSelection: string[]
}

export interface CosimStudyView {
  id: number
  sessionId: number
  status: string
  revision: number
  templateCaseId: string
  snapshotId: string
  intent: unknown
  config: CosimStudyConfig
  createdAtMs: number
  updatedAtMs: number
  confirmedAtMs: number | null
  validationErrors?: string[]
}

export const COSIM_RESULTS = [
  'bus_voltage',
  'pcc_exchange',
  'coupling_status',
  'event',
  'summary',
] as const

export interface CosimDataset {
  name: string
  datasetId?: string | null
  fileName: string
  schema: Array<{name: string; dtype: string; nullable: boolean; unit?: string | null}>
  schemaHash: string
  rowCount: number
  sizeBytes: number
  sha256: string
}

export interface CosimRunView {
  id: number
  sessionId: number
  studyId: number
  studyRevision: number
  clientRunId: string
  status: string
  stage: string
  helicsSnapshotId: string
  configSha256: string
  createdAtMs: number
  startedAtMs: number | null
  finishedAtMs: number | null
  error?: {code?: string; message?: string} | null
  datasets: CosimDataset[]
}

export interface CosimDatasetPage {
  columns: string[]
  rows: unknown[][]
  offset: number
  nextOffset: number | null
}

export interface CosimRunDeletionImpact {
  status: string
  resultCount: number
  resultBytes: number
  inputArtifactCount: number
  derivedReferenceCount: number
  promotedReferenceCount: number
  resultIds: number[]
}

export interface CosimRunDeletionPreview {
  impactToken: string
  impact: CosimRunDeletionImpact
  expiresAt: string
}

export interface CosimStudyPage {
  studies: CosimStudyView[]
  nextOffset: number | null
}
