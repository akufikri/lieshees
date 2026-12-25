import { z } from "zod";

export function isValidUpstream(raw: string): boolean {
  try {
    const url = new URL(raw);
    if (url.protocol !== "http:" && url.protocol !== "https:") return false;
    if (!url.hostname) return false;
    if (url.username || url.password) return false;
    if (url.search || url.hash) return false;
    return url.pathname === "" || url.pathname === "/";
  } catch {
    return false;
  }
}

const upstreamSchema = z
  .string()
  .trim()
  .min(1, "Enter an upstream origin.")
  .max(2048, "Upstream origin is too long.")
  .refine(
    isValidUpstream,
    "Use an http:// or https:// origin with no credentials, path, query or fragment.",
  );

export const loginSchema = z
  .object({
    username: z
      .string()
      .trim()
      .min(1, "Username is required.")
      .max(128, "Username is too long."),
    password: z
      .string()
      .min(1, "Password is required.")
      .max(1024, "Password is too long."),
    mode: z.enum(["totp", "recovery"]),
    factor: z.string().trim().min(1, "Authentication code is required."),
  })
  .superRefine((values, ctx) => {
    if (values.mode === "totp" && !/^\d{6}$/.test(values.factor)) {
      ctx.addIssue({
        code: "custom",
        path: ["factor"],
        message: "Enter the 6-digit authenticator code.",
      });
    }
  });

export type LoginFormValues = z.infer<typeof loginSchema>;

export const domainCreateSchema = z.object({
  hostname: z
    .string()
    .trim()
    .min(1, "Enter a domain name.")
    .max(253, "Domain name is too long.")
    .regex(
      /^[A-Za-z0-9.-]+$/,
      "Use an ASCII hostname without scheme, port or path.",
    ),
  upstream: upstreamSchema,
});

export type DomainCreateValues = z.infer<typeof domainCreateSchema>;

export const domainEditSchema = z.object({
  upstream: upstreamSchema,
});

export type DomainEditValues = z.infer<typeof domainEditSchema>;

const POLICY_SCOPE_PATTERN = /^\/[A-Za-z0-9\-._~*/]*$/;

export function parsePolicyPaths(raw: string): string[] {
  return raw
    .split(/[\n,]/)
    .map((value) => value.trim())
    .filter(Boolean);
}

export function isValidPolicyScope(pattern: string): boolean {
  return (
    pattern.length > 0 &&
    pattern.length <= 128 &&
    pattern.startsWith("/") &&
    !pattern.includes("..") &&
    !pattern.includes("**") &&
    POLICY_SCOPE_PATTERN.test(pattern)
  );
}

export const policyCreateSchema = z
  .object({
    domain_id: z.string().min(1, "Select a verified domain."),
    mode: z.enum(["observe", "challenge"]),
    trigger: z.enum(["managed", "always"]),
    paths: z.string(),
    risk_threshold: z.string(),
    difficulty: z.enum(["easy", "standard"]),
    variant: z.enum(["auto", "0", "1", "2", "3", "4", "5", "6", "7"]),
  })
  .superRefine((values, ctx) => {
    if (values.mode !== "challenge") return;
    const paths = parsePolicyPaths(values.paths);
    if (paths.length === 0 || paths.length > 32) {
      ctx.addIssue({
        code: "custom",
        path: ["paths"],
        message: "Enter 1 to 32 comma-separated route patterns starting with /.",
      });
    } else {
      const invalid = paths.find((path) => !isValidPolicyScope(path));
      if (invalid) {
        ctx.addIssue({
          code: "custom",
          path: ["paths"],
          message: `Invalid route scope "${invalid}". Use a leading /, ASCII path characters and single * wildcards.`,
        });
      }
    }
    const threshold = values.risk_threshold.trim();
    if (threshold !== "") {
      const value = Number(threshold);
      if (!Number.isFinite(value) || value < 0 || value > 1) {
        ctx.addIssue({
          code: "custom",
          path: ["risk_threshold"],
          message: "Risk threshold must be a number from 0 to 1, or blank.",
        });
      }
    }
  });

export type PolicyCreateValues = z.infer<typeof policyCreateSchema>;
