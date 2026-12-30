// @vitest-environment node
import { readFileSync } from "node:fs";
import { afterEach, expect, it, vi } from "vitest";

const workflow = readFileSync(new URL("../../.github/workflows/release-build.yml", import.meta.url), "utf8").replaceAll(
  "\r\n",
  "\n",
);
const job = workflow.split("\n  updater-manifest:")[1]!;
// The script is a YAML block scalar: it runs while the lines stay indented under it.
// The first line that leaves that indentation starts the next job, so the extracted
// script is the manifest's own and never runs into the job that follows it.
const script = job
  .split("          script: |\n")[1]!
  .split(/\n(?![ ])/)[0]!
  .replace(/^ {12}/gm, "");
const run = new Function("github", "context", "core", `return (async () => {${script}\n})();`);

afterEach(() => vi.unstubAllEnvs());

it.each(["v0.1.42", "v0.1.57-nightly.20261201"])(
  "publishes signed portable updates for both Windows architectures alongside the installers (%s)",
  async (tag) => {
    vi.stubEnv("TAG", tag);
    vi.stubEnv("RELEASE_ID", "42");
    const version = tag.slice(1);
    const nightly = tag.includes("-nightly.");
    const bundles = [
      "GitIDEA_aarch64.AppImage",
      "GitIDEA_arm64.deb",
      "GitIDEA.aarch64.rpm",
      "GitIDEA_amd64.AppImage",
      "GitIDEA_amd64.deb",
      "GitIDEA.x86_64.rpm",
      "GitIDEA_aarch64.app.tar.gz",
      "GitIDEA_x64.app.tar.gz",
      "GitIDEA_arm64_en-US.msi",
      "GitIDEA_arm64-setup.exe",
      "GitIDEA_x64_en-US.msi",
      "GitIDEA_x64-setup.exe",
      `GitIDEA_${version}_windows_x64_portable.zip`,
      `GitIDEA_${version}_windows_arm64_portable.zip`,
    ].filter((name) => !nightly || !name.endsWith(".rpm"));
    const assets = bundles.flatMap((name, id) => [
      { name, id: id * 2 },
      { name: `${name}.sig`, id: id * 2 + 1 },
    ]);
    const upload = vi.fn();
    const failed = vi.fn();
    const outputs = new Map<string, string>();
    await run(
      {
        paginate: async () => assets,
        rest: {
          repos: {
            listReleaseAssets: vi.fn(),
            getRelease: async () => ({ data: { body: "Release notes" } }),
            getReleaseAsset: async ({ asset_id }: { asset_id: number }) => ({
              data: Buffer.from(`signature-${asset_id}\n`),
            }),
            uploadReleaseAsset: upload,
          },
        },
      },
      { repo: { owner: "luode0320", repo: "idea-git" } },
      {
        notice: vi.fn(),
        info: vi.fn(),
        setFailed: failed,
        setOutput: (name: string, value: string) => outputs.set(name, value),
      },
    );
    expect(failed).not.toHaveBeenCalled();
    // The caller publishes on this verdict, not on the workflow's own conclusion.
    expect(outputs.get("publishable")).toBe("true");
    const manifest = JSON.parse(upload.mock.calls[0]![0].data);
    for (const [arch, filename] of [
      ["x86_64", "x64"],
      ["aarch64", "arm64"],
    ]) {
      const name = `GitIDEA_${version}_windows_${filename}_portable.zip`;
      const sig = assets.find((a) => a.name === `${name}.sig`)!;
      expect(manifest.platforms[`windows-${arch}-portable`]).toEqual({
        signature: `signature-${sig.id}`,
        url: `https://github.com/luode0320/idea-git/releases/download/${tag}/${name}`,
      });
      expect(manifest.platforms[`windows-${arch}`].url).toContain("_en-US.msi");
      expect(manifest.platforms[`windows-${arch}-nsis`].url).toContain("-setup.exe");
    }
    if (nightly) {
      expect(manifest.platforms["linux-x86_64-rpm"]).toBeUndefined();
      expect(manifest.platforms["linux-aarch64-rpm"]).toBeUndefined();
    } else {
      expect(manifest.platforms["linux-x86_64-rpm"]).toBeDefined();
      expect(manifest.platforms["linux-aarch64-rpm"]).toBeDefined();
    }
  },
);

// A platform whose hosted runner was never acquired must not block the release: its
// keys are simply absent from latest.json, and the verdict stays publishable. A build
// that ran and broke must block it.
it.each([
  ["never acquired", true, "true"],
  ["broken build", false, "false"],
])("reports the release as %s", async (_case, notAcquired, expected) => {
  vi.stubEnv("TAG", "v0.1.42");
  vi.stubEnv("RELEASE_ID", "42");
  const bundles = [
    "GitIDEA_aarch64.AppImage",
    "GitIDEA_amd64.AppImage",
    "GitIDEA_arm64.deb",
    "GitIDEA.aarch64.rpm",
    "GitIDEA_amd64.deb",
    "GitIDEA.x86_64.rpm",
    "GitIDEA_arm64_en-US.msi",
    "GitIDEA_arm64-setup.exe",
    "GitIDEA_x64_en-US.msi",
    "GitIDEA_x64-setup.exe",
    "GitIDEA_0.1.42_windows_x64_portable.zip",
    "GitIDEA_0.1.42_windows_arm64_portable.zip",
  ];
  const assets = bundles.flatMap((name, id) => [
    { name, id: id * 2 },
    { name: `${name}.sig`, id: id * 2 + 1 },
  ]);
  const failed = vi.fn();
  const outputs = new Map<string, string>();
  const listAnnotations = vi.fn();
  const github = {
    paginate: async (route: unknown, params?: { check_run_id?: number }) => {
      if (route !== listAnnotations) return assets;
      if (params?.check_run_id === 3 || params?.check_run_id === 4) return [];
      return [{ message: notAcquired ? "The job was not acquired by Runner of type hosted" : "boom" }];
    },
    rest: {
      repos: {
        listReleaseAssets: vi.fn(),
        getRelease: async () => ({ data: { body: "Release notes" } }),
        getReleaseAsset: async ({ asset_id }: { asset_id: number }) => ({
          data: Buffer.from(`signature-${asset_id}\n`),
        }),
        uploadReleaseAsset: vi.fn(),
      },
      actions: {
        listJobsForWorkflowRun: async () => ({
          data: {
            jobs: [
              { id: 3, name: "binaries / Server (macOS arm64)" },
              { id: 4, name: "binaries / Server (macOS x64)" },
              { id: 1, name: "binaries / Build (macOS arm64)" },
              { id: 2, name: "binaries / Build (macOS x64)" },
            ],
          },
        }),
      },
      checks: { listAnnotations },
    },
  };
  await run(
    github,
    { repo: { owner: "luode0320", repo: "idea-git" }, runId: 7 },
    {
      notice: vi.fn(),
      info: vi.fn(),
      warning: vi.fn(),
      setFailed: failed,
      setOutput: (name: string, value: string) => outputs.set(name, value),
    },
  );
  expect(outputs.get("publishable")).toBe(expected);
  if (notAcquired) {
    expect(failed).not.toHaveBeenCalled();
  } else {
    expect(failed).toHaveBeenCalled();
  }
});

// A transient error while uploading latest.json must not leave the verdict publishable.
it("does not report publishable when uploading latest.json fails", async () => {
  vi.stubEnv("TAG", "v0.1.42");
  vi.stubEnv("RELEASE_ID", "42");
  const bundles = [
    "GitIDEA_aarch64.AppImage",
    "GitIDEA_arm64.deb",
    "GitIDEA.aarch64.rpm",
    "GitIDEA_amd64.AppImage",
    "GitIDEA_amd64.deb",
    "GitIDEA.x86_64.rpm",
    "GitIDEA_aarch64.app.tar.gz",
    "GitIDEA_x64.app.tar.gz",
    "GitIDEA_arm64_en-US.msi",
    "GitIDEA_arm64-setup.exe",
    "GitIDEA_x64_en-US.msi",
    "GitIDEA_x64-setup.exe",
    "GitIDEA_0.1.42_windows_x64_portable.zip",
    "GitIDEA_0.1.42_windows_arm64_portable.zip",
  ];
  const assets = bundles.flatMap((name, id) => [
    { name, id: id * 2 },
    { name: `${name}.sig`, id: id * 2 + 1 },
  ]);
  const failed = vi.fn();
  const outputs = new Map<string, string>();
  await expect(
    run(
      {
        paginate: async () => assets,
        rest: {
          repos: {
            listReleaseAssets: vi.fn(),
            getRelease: async () => ({ data: { body: "Release notes" } }),
            getReleaseAsset: async ({ asset_id }: { asset_id: number }) => ({
              data: Buffer.from(`signature-${asset_id}\n`),
            }),
            uploadReleaseAsset: async () => {
              throw new Error("other side closed");
            },
          },
        },
      },
      { repo: { owner: "luode0320", repo: "idea-git" } },
      {
        notice: vi.fn(),
        info: vi.fn(),
        warning: vi.fn(),
        setFailed: failed,
        setOutput: (name: string, value: string) => outputs.set(name, value),
      },
    ),
  ).rejects.toThrow("other side closed");
  expect(outputs.get("publishable")).not.toBe("true");
  expect(failed).not.toHaveBeenCalled();
});

// The publish job must act on the manifest's verdict, not on the workflow's conclusion:
// a platform whose runner was never acquired ends as `cancelled` and fails the whole
// workflow, so a publish that only trusted the conclusion would never run.
it("publishes on the manifest's verdict, not on the workflow's conclusion", () => {
  const publish = workflow.split("\n  publish:\n")[1]!;
  expect(publish).toContain("needs: [updater-manifest]");
  expect(publish).toContain("needs.updater-manifest.result == 'success'");
  expect(publish).toContain("needs.updater-manifest.outputs.publishable == 'true'");
  // The job must run even when the build workflow as a whole failed.
  expect(publish).toContain("always()");
  // The caller must not publish on its own: the verdict lives in the build workflow.
  const caller = readFileSync(new URL("../../.github/workflows/release.yml", import.meta.url), "utf8").replaceAll(
    "\r\n",
    "\n",
  );
  expect(caller).not.toContain("draft: false");
});
