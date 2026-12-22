import { isImagePath } from "../src/lib/downloads/localFilePath";
import { testDevice } from "./deviceFixture";
import { Blob } from "node:buffer";
import { beforeEach, afterEach, expect, test, vi } from "vitest";
const { imageUrl } = testDevice.previews;
const { pathFileContent } = testDevice.fileApi;
testDevice.access.uploadStorageScope = async () => "test-device";
vi.mock("../src/api/sessionFiles", async (importOriginal) => {
  const original = await importOriginal();
  const mocked = {
    pathFileContent: vi.fn(),
  };
  return {
    ...original,
    ...mocked,
    createFileApi: (device) => ({ ...original.createFileApi(device), ...mocked }),
  };
});
beforeEach(() => {
  vi.stubGlobal("Blob", Blob);
  vi.spyOn(URL, "createObjectURL").mockReturnValue("blob:preview");
});
afterEach(() => {
  vi.unstubAllGlobals();
  vi.clearAllMocks();
  vi.restoreAllMocks();
});

test("preview trusts the response type and refuses active content", async () => {
  for (const type of ["image/svg+xml", "text/html", "application/octet-stream"]) {
    vi.mocked(pathFileContent).mockResolvedValueOnce(
      new Response("<svg/>", { headers: { "Content-Type": type } }),
    );
    expect(await imageUrl("s", `/work/${type}`)).toBeNull();
  }
});

test("preview rejects files that grew beyond the preview limit", async () => {
  vi.mocked(pathFileContent).mockResolvedValueOnce(
    new Response("", {
      headers: { "Content-Type": "image/png", "Content-Length": String(25 * 1024 * 1024 + 1) },
    }),
  );
  expect(await imageUrl("s", "/work/grew.png")).toBeNull();
});

test("preview accepts an image at the 25 MiB preview limit", async () => {
  vi.mocked(pathFileContent).mockResolvedValueOnce(
    new Response(new Uint8Array(25 * 1024 * 1024), {
      headers: { "Content-Type": "image/png" },
    }),
  );
  expect(await imageUrl("s", "/work/25-mib.png")).toBe("blob:preview");
  expect(vi.mocked(URL.createObjectURL).mock.calls[0][0].size).toBe(25 * 1024 * 1024);
});

test("preview caches one object URL per attached image while in use", async () => {
  vi.mocked(pathFileContent).mockResolvedValueOnce(
    new Response("png-bytes", { headers: { "Content-Type": "image/png" } }),
  );
  const first = await imageUrl("s", "/work/cached.png");
  const second = await imageUrl("s", "/work/cached.png");
  expect(first).toBe("blob:preview");
  expect(second).toBe(first);
  expect(await vi.mocked(URL.createObjectURL).mock.calls[0][0].text()).toBe("png-bytes");
  expect(URL.createObjectURL).toHaveBeenCalledTimes(1);
  expect(pathFileContent).toHaveBeenCalledTimes(1);
});

test("preview replaces a cached object URL when the file version changes", async () => {
  vi.mocked(pathFileContent)
    .mockResolvedValueOnce(new Response("old-bytes", { headers: { "Content-Type": "image/png" } }))
    .mockResolvedValueOnce(new Response("new-bytes", { headers: { "Content-Type": "image/png" } }));
  vi.mocked(URL.createObjectURL)
    .mockReturnValueOnce("blob:old-preview")
    .mockReturnValueOnce("blob:new-preview");

  expect(await imageUrl("s", "/work/replaced.png", 'W/"9-1"')).toBe("blob:old-preview");
  expect(await imageUrl("s", "/work/replaced.png", 'W/"9-1"')).toBe("blob:old-preview");
  expect(await imageUrl("s", "/work/replaced.png", 'W/"9-2"')).toBe("blob:new-preview");
  expect(await imageUrl("s", "/work/replaced.png")).toBe("blob:new-preview");
  expect(pathFileContent).toHaveBeenCalledTimes(2);
});

test("concurrent views share one preview across sessions until the last release", async () => {
  const revoke = vi.spyOn(URL, "revokeObjectURL").mockImplementation(() => {});
  vi.mocked(pathFileContent).mockImplementation(
    async () => new Response("png", { headers: { "Content-Type": "image/png" } }),
  );
  const path = "/work/shared.png";
  const [tile, quote, viewer] = await Promise.all([
    imageUrl("old", path, "v1"),
    imageUrl("new", path),
    imageUrl("new", path, "v1"),
  ]);
  expect(pathFileContent).toHaveBeenCalledTimes(1);
  const { release } = testDevice.previews;
  release(tile);
  release(quote);
  expect(revoke).not.toHaveBeenCalled();
  release(viewer);
  expect(revoke).toHaveBeenCalledExactlyOnceWith("blob:preview");
  release(await imageUrl("new", path));
  expect(pathFileContent).toHaveBeenCalledTimes(2);
  expect(pathFileContent).toHaveBeenLastCalledWith("new", path);
});

test.each([
  ["avif", "image/avif"],
  ["BMP", "image/bmp"],
  ["ico", "image/x-icon"],
])("routes %s to raster previews", async (ext, type) => {
  const path = "/work/chart." + ext;
  expect(isImagePath(path)).toBe(true);
  vi.mocked(pathFileContent).mockResolvedValueOnce(
    new Response("image", { headers: { "Content-Type": type } }),
  );
  expect(await imageUrl("s", path)).toBe("blob:preview");
});
