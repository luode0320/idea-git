import { describe, expect, it } from "vitest";
import { solutionFolders, solutionPaths, jsonOutput, dotnetTestArgs, globalRunner, type DotnetProject } from "./dotnet";

const project: DotnetProject = {
  path: "C:/My Repo/Tests.csproj",
  name: "Tests",
  frameworks: ["net9.0"],
  configurations: ["Debug", "Release"],
  references: [],
  packages: [],
  test: true,
  runner: "vstest",
  adapter: "mstest",
  trx: true,
};
describe(".NET workspace formats and runners", () => {
  it("reads global.json comments and trailing commas without changing string values", () => {
    expect(
      globalRunner(
        '{ // comment\n "test": { "runner": "Microsoft.Testing.Platform", }, "unused": "https://example.com/,}", }',
      ),
    ).toBe("mtp");
  });
  it("resolves solution projects, XML entities and external references", () => {
    expect(
      solutionPaths(
        'Project("id") = "Tests", "..\\outside\\Tests.csproj", "id"\nProject("id") = "Folder", "Folder", "id"',
        false,
        "C:/repo",
      ),
    ).toEqual(["C:/outside/Tests.csproj"]);
    expect(
      solutionPaths(
        '<Solution><Folder Name="src"><Project Path="A&amp;B/App.csproj" /></Folder></Solution>',
        true,
        "/repo",
      ),
    ).toEqual(["/repo/A&B/App.csproj"]);
  });
  it("lists every MSBuild project a solution names, not only C#, F# and VB ones (#9255)", () => {
    expect(
      solutionPaths(
        '<Solution><Project Path="client/client.esproj" /><Project Path="server/server.csproj" /></Solution>',
        true,
        "/repo",
      ),
    ).toEqual(["/repo/client/client.esproj", "/repo/server/server.csproj"]);
    expect(
      solutionPaths(
        'Project("id") = "Db", "Db\\Db.sqlproj", "id"\nProject("id") = "Native", "Native\\Native.vcxproj", "id"\nProject("id") = "Folder", "Folder", "id"',
        false,
        "/repo",
      ),
    ).toEqual(["/repo/Db/Db.sqlproj", "/repo/Native/Native.vcxproj"]);
    expect(
      solutionFolders(
        '<Solution><Folder Name="/web/"><Project Path="client/client.esproj" /></Folder></Solution>',
        true,
        "/repo",
      ),
    ).toEqual([{ path: ["web"], files: [], projects: ["/repo/client/client.esproj"] }]);
  });
  it("reads JSON despite SDK banners", () => {
    expect(jsonOutput('Welcome\n{"Properties":{"TargetFramework":"net9.0"}}\n')).toEqual({
      Properties: { TargetFramework: "net9.0" },
    });
  });
  it.each(["vstest", "mtp", "mtp-legacy"] as const)(
    "keeps %s discovery arguments in the correct command layer",
    (runner) => {
      const args = dotnetTestArgs({ ...project, runner }, "net9.0", ["--list-tests"], "Release");
      expect(args.includes("--project")).toBe(runner === "mtp");
      expect(args.includes("--")).toBe(runner === "mtp-legacy");
      expect(args.at(-1)).toBe("--list-tests");
    },
  );
});
