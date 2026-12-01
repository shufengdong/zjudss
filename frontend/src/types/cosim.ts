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
  'branch_current',
  'device_state',
  'pcc_exchange',
  'coupling_status',
  'event',
  'summary',
] as const
