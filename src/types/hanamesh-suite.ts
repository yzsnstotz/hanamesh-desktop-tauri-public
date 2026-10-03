export interface HanameshSuiteComponent {
  package: string
  currentVersion: string | null
  currentSpec: string | null
  targetVersion: string
  targetArtifact: string
  targetSha256: string
  installed: boolean
  upToDate: boolean
}

export interface HanameshSuiteStatus {
  profile: string
  source: string
  components: HanameshSuiteComponent[]
  upgradeAvailable: boolean
  retryAvailable: boolean
  rollbackAvailable: boolean
  lastError: string | null
}
