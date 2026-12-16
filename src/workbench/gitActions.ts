

export interface GitActionContext {
  repositories: string[];
  branch: { name: string; fullRef: string; remote: boolean } | null;
}

export interface GitActionArgument {
  gitAction: GitActionContext;
}

export function isGitActionArgument(arg: unknown): arg is GitActionArgument {
  const context = (arg as Partial<GitActionArgument> | undefined | null)?.gitAction;
  return (
    !!context &&
    Array.isArray(context.repositories) &&
    context.repositories.every((repo) => typeof repo === "string") &&
    (context.branch === null ||
      (typeof context.branch?.name === "string" &&
        typeof context.branch.fullRef === "string" &&
        typeof context.branch.remote === "boolean"))
  );
}

export interface RevisionComparison {
  repository: string;
  left: string;
  right: string;
  leftLabel?: string | null;
  rightLabel?: string | null;
}

type RevisionComparisonService = (comparison: RevisionComparison) => void;
let comparisonService: RevisionComparisonService | undefined;

export function provideRevisionComparisonService(open: RevisionComparisonService): () => void {
  comparisonService = open;
  return () => {
    if (comparisonService === open) comparisonService = undefined;
  };
}
