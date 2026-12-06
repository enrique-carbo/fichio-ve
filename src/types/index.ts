export type VaultSummary = {
  deviceId: string;
  patients: number;
  sessions: number;
  recoveredFromBackup: boolean;
};

export type VaultStatus = {
  exists: boolean;
  unlocked: boolean;
  summary: VaultSummary | null;
  canCreate: boolean;
  devCreate: boolean;
  android: boolean;
};

export type CreatedVault = {
  phrase: string;
  summary: VaultSummary;
};

export type PractitionerProfile = {
  fullName: string;
  specialty: string;
  licenseNumber: string;
};

export type ExportSummary = {
  mediaCount: number;
  mediaBytes: number;
  missingMedia: number;
  exportedMarked: boolean;
};

export type RestoredVault = {
  summary: VaultSummary;
  mediaFiles: number;
  mediaBytes: number;
  missingMedia: number;
};

export type MediaInfo = {
  hash: string;
  width: number;
  height: number;
  thumbnailWidth: number;
  thumbnailHeight: number;
};

export type SavedPhoto = {
  patientId: string;
  sessionId: string;
  patientName: string;
  patientCode: string;
  patients: number;
  sessions: number;
};

export type PatientSummary = {
  id: string;
  code: string;
  fullName: string;
  externalId: string | null;
  tags: string[];
  updatedAt: number;
  sessions: number;
  photos: number;
  lastSessionAt: number | null;
};

export type AttachmentSummary = {
  hash: string;
  label: string | null;
  createdAt: number;
  hasClinical: boolean;
  hasThumbnail: boolean;
};

export type RevisionSummary = {
  id: string;
  createdAt: number;
  text: string;
  isCurrent: boolean;
};

export type SessionSummary = {
  id: string;
  date: number;
  updatedAt: number;
  deleted: boolean;
  note: string | null;
  revisions: RevisionSummary[];
  attachments: AttachmentSummary[];
};

export type PatientDetail = {
  patient: PatientSummary;
  sessions: SessionSummary[];
};

export type NewRevision = {
  patientId: string;
  sessionId: string;
  revisionId: string;
};
