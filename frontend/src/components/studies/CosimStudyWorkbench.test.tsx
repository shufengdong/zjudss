import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { expect, it, vi } from 'vitest'
const view = vi.hoisted(() => ({
  id: 1, sessionId: 1, status: 'draft', revision: 1, templateCaseId: 'ieee34_one_microgrid',
  snapshotId: 'snap-1', intent: {}, createdAtMs: 1, updatedAtMs: 1, confirmedAtMs: null,
  config: {
    engineKind: 'psa_helics', templateCaseId: 'ieee34_one_microgrid', snapshotId: 'snap-1',
    federates: [
      { federateId: 'dn', role: 'distribution', modelVersionId: null, modelContentHash: null },
      { federateId: 'mg1', role: 'microgrid', modelVersionId: null, modelContentHash: null },
    ],
    dataBindings: [], structs: [], resultSelection: ['bus_voltage','pcc_exchange','coupling_status','summary'],
    pccs: [{ pccId: 'mg1', fromFederate: 'dn', toFederate: 'mg1', distributionBus: '824', microgridBus: 'pcc_mg1', zbR: 0.01, zbX: 0.03 }],
  },
}))

vi.mock('../../api/client', () => ({
  listCosimTemplates: vi.fn().mockResolvedValue([{ caseId: 'ieee34_one_microgrid', study: 'qsts', variant: 'one_mg', networks: ['dn','mg1'], microgrids: ['mg1'], tickCount: 61, stepS: 60, pccDefaults: [] }]),
  listVersions: vi.fn().mockResolvedValue([{ id: '7', workspaceId: '1', contentHash: 'a'.repeat(64), description: '版本 7', sourceSummary: {}, engineContractVersion: 'v', tables: [], createdAt: 'now' }]),
  listDataResources: vi.fn().mockResolvedValue({ resources: [], nextCursor: null }),
  createCosimStudy: vi.fn().mockResolvedValue(view),
  getCosimStudy: vi.fn().mockResolvedValue(view),
  updateCosimStudy: vi.fn().mockImplementation((_id, revision, config) => Promise.resolve({ ...view, revision: revision + 1, config })),
  confirmCosimStudy: vi.fn().mockImplementation((_id, revision) => Promise.resolve({ ...view, status: 'confirmed', revision, config: view.config })),
  cancelCosimStudy: vi.fn().mockResolvedValue(undefined),
}))

import CosimStudyWorkbench from './CosimStudyWorkbench'

it('creates and saves a multi-network study with model versions', async () => {
  const notify = vi.fn()
  render(<CosimStudyWorkbench sessionId="1" onClose={vi.fn()} notify={notify} />)
  const template = await screen.findByLabelText('选择已发布 QSTS 模板')
  await waitFor(() => expect(template).toHaveValue('ieee34_one_microgrid'))
  fireEvent.click(screen.getByRole('button', { name: '创建研究配置' }))
  await screen.findByText('HELICS 联合仿真研究')
  expect(await screen.findByText('网络模型')).toBeInTheDocument()
  fireEvent.change(screen.getByLabelText('dn模型版本'), { target: { value: '7' } })
  fireEvent.change(screen.getByLabelText('mg1模型版本'), { target: { value: '7' } })
  fireEvent.click(screen.getByRole('button', { name: '保存' }))
  const { updateCosimStudy } = await import('../../api/client')
  await waitFor(() => expect(updateCosimStudy).toHaveBeenCalled())
  const call = vi.mocked(updateCosimStudy).mock.calls[0]
  expect(call[1]).toBe(1)
  expect(call[2].federates.every((federate) => federate.modelVersionId === 7)).toBe(true)
})

it('edits a PCC and confirms after saving', async () => {
  render(<CosimStudyWorkbench sessionId="1" studyId={1} onClose={vi.fn()} notify={vi.fn()} />)
  const bus = await screen.findByLabelText('mg1配网母线')
  fireEvent.change(bus, { target: { value: '834' } })
  fireEvent.click(screen.getByRole('button', { name: '确认冻结' }))
  const { updateCosimStudy, confirmCosimStudy } = await import('../../api/client')
  await waitFor(() => expect(confirmCosimStudy).toHaveBeenCalled())
  const updateCalls = vi.mocked(updateCosimStudy).mock.calls
  expect(updateCalls[updateCalls.length - 1][2].pccs[0].distributionBus).toBe('834')
  const confirmCalls = vi.mocked(confirmCosimStudy).mock.calls
  expect(confirmCalls[confirmCalls.length - 1][1]).toBe(2)
})
