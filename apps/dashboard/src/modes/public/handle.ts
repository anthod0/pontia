import type { ParamMatcher } from "@sveltejs/kit";
import { isValidDeviceHandle } from "@pontia/remote-access-core/deviceHandle";

export const match: ParamMatcher = isValidDeviceHandle;
