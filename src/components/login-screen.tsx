"use client";

import { useState } from "react";
import { zodResolver } from "@hookform/resolvers/zod";
import { useForm } from "react-hook-form";
import {
  CircleCheck,
  CircleAlert,
  Eye,
  EyeOff,
  RefreshCw,
  ShieldCheck,
} from "lucide-react";
import { Logo } from "@/components/logo";
import { Notice } from "@/components/notice";
import { StatusArt } from "@/components/status-art";
import {
  Alert,
  AlertDescription,
  AlertTitle,
} from "@/components/ui/alert";
import { Button } from "@/components/ui/button";
import { Card } from "@/components/ui/card";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Tabs, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { useAuth } from "@/components/auth-provider";
import { errorMessage } from "@/lib/api";
import { loginSchema, type LoginFormValues } from "@/lib/schemas";

export function LoginScreen() {
  const { login, reauthMessage } = useAuth();
  const [showPassword, setShowPassword] = useState(false);
  const [submitError, setSubmitError] = useState<string | null>(null);
  const [submitting, setSubmitting] = useState(false);

  const form = useForm<LoginFormValues>({
    resolver: zodResolver(loginSchema),
    defaultValues: {
      username: "",
      password: "",
      mode: "totp",
      factor: "",
    },
  });
  const mode = form.watch("mode");
  const errors = form.formState.errors;

  async function onSubmit(values: LoginFormValues) {
    setSubmitting(true);
    setSubmitError(null);
    try {
      await login({
        username: values.username,
        password: values.password,
        mode: values.mode,
        factor: values.factor,
      });
    } catch (error: unknown) {
      setSubmitError(errorMessage(error));
      setSubmitting(false);
    }
  }

  function changeMode(nextMode: "totp" | "recovery") {
    form.setValue("mode", nextMode);
    form.setValue("factor", "");
    form.clearErrors("factor");
  }

  return (
    <div className="grid min-h-screen lg:grid-cols-[1.05fr_1fr]">
      <section className="relative hidden overflow-hidden border-r border-border bg-[#e9f0e4] p-12 lg:flex lg:flex-col lg:justify-between">
        <div className="flex items-center gap-2.5 text-[24px] font-bold tracking-[-1px]">
          <Logo className="size-8" />
          Lieshees
        </div>
        <div className="relative max-w-lg">
          <h1 className="text-[38px] font-semibold leading-[1.12] tracking-[-1.8px]">
            Self-hosted defense and deception control plane.
          </h1>
          <p className="mt-4 text-[15px] leading-relaxed text-muted-foreground">
            Manage protected domains, versioned policy snapshots, stored
            security events and administrative audit history from one place.
          </p>
          <ul className="mt-8 grid gap-3 text-sm">
            {[
              "DNS ownership verification and upstream origin management",
              "Policy drafts, publication and rollback with snapshot tracking",
              "Read-only observability for events, incidents and storage",
            ].map((item) => (
              <li key={item} className="flex items-start gap-2.5">
                <CircleCheck className="mt-0.5 size-4 shrink-0 text-primary" />
                <span>{item}</span>
              </li>
            ))}
          </ul>
        </div>
        <div className="relative -mx-12 -mb-12">
          <StatusArt className="h-36 w-full opacity-90" />
        </div>
      </section>

      <section className="flex items-center justify-center px-5 py-10 sm:px-8">
        <Card className="w-full max-w-[430px] gap-0 rounded-[16px] border border-border bg-card px-6 py-7 shadow-[0_12px_40px_#2237270a] sm:px-8">
          <div className="mb-6 flex items-center gap-2.5 lg:hidden">
            <Logo className="size-8" />
            <span className="text-xl font-bold tracking-[-0.7px]">
              Lieshees
            </span>
          </div>
          <div className="mb-6">
            <h2 className="text-[24px] font-semibold tracking-[-0.8px]">
              Sign in to the control plane
            </h2>
            <p className="mt-1.5 text-sm leading-relaxed text-muted-foreground">
              Use the administrator credentials provisioned with{" "}
              <code className="rounded bg-muted px-1.5 py-0.5 text-xs">
                create-admin
              </code>
              .
            </p>
          </div>

          {reauthMessage && (
            <Notice tone="warning" className="mb-4">
              {reauthMessage}
            </Notice>
          )}

          <form
            onSubmit={form.handleSubmit(onSubmit)}
            noValidate
            className="grid gap-4"
          >
            <div className="grid gap-1.5">
              <Label htmlFor="username">Username</Label>
              <Input
                id="username"
                autoComplete="username"
                placeholder="admin"
                aria-invalid={Boolean(errors.username)}
                {...form.register("username")}
              />
              {errors.username && (
                <p className="text-xs text-destructive">
                  {errors.username.message}
                </p>
              )}
            </div>

            <div className="grid gap-1.5">
              <Label htmlFor="password">Password</Label>
              <div className="relative">
                <Input
                  id="password"
                  type={showPassword ? "text" : "password"}
                  autoComplete="current-password"
                  className="pr-10"
                  aria-invalid={Boolean(errors.password)}
                  {...form.register("password")}
                />
                <Button
                  type="button"
                  variant="ghost"
                  size="icon-sm"
                  className="absolute right-1 top-1/2 -translate-y-1/2"
                  aria-label={showPassword ? "Hide password" : "Show password"}
                  onClick={() => setShowPassword((value) => !value)}
                >
                  {showPassword ? <EyeOff /> : <Eye />}
                </Button>
              </div>
              {errors.password && (
                <p className="text-xs text-destructive">
                  {errors.password.message}
                </p>
              )}
            </div>

            <div className="grid gap-2">
              <Tabs
                value={mode}
                onValueChange={(value) =>
                  changeMode(value === "recovery" ? "recovery" : "totp")
                }
              >
                <TabsList className="w-full">
                  <TabsTrigger value="totp">Authenticator code</TabsTrigger>
                  <TabsTrigger value="recovery">Recovery code</TabsTrigger>
                </TabsList>
              </Tabs>
              <Label htmlFor="factor">
                {mode === "totp" ? "6-digit code" : "Recovery code"}
              </Label>
              <Input
                id="factor"
                inputMode={mode === "totp" ? "numeric" : "text"}
                autoComplete="one-time-code"
                placeholder={mode === "totp" ? "123456" : "Enter recovery code"}
                aria-invalid={Boolean(errors.factor)}
                {...form.register("factor")}
              />
              <p className="text-xs text-muted-foreground">
                {mode === "totp"
                  ? "Code from your authenticator app. Each code can be used once."
                  : "One unused recovery code. It is consumed after a successful sign-in."}
              </p>
              {errors.factor && (
                <p className="text-xs text-destructive">
                  {errors.factor.message}
                </p>
              )}
            </div>

            {submitError && (
              <Alert variant="destructive">
                <CircleAlert />
                <AlertTitle>Sign-in failed</AlertTitle>
                <AlertDescription>{submitError}</AlertDescription>
              </Alert>
            )}

            <Button type="submit" size="lg" disabled={submitting}>
              {submitting ? (
                <RefreshCw className="animate-spin" />
              ) : (
                <ShieldCheck />
              )}
              {submitting ? "Signing in…" : "Sign in"}
            </Button>
          </form>
        </Card>
      </section>
    </div>
  );
}

export function ConnectionErrorScreen({
  message,
  onRetry,
}: {
  message: string;
  onRetry: () => void;
}) {
  return (
    <div className="flex min-h-screen items-center justify-center px-5 py-10">
      <Card className="w-full max-w-[460px] gap-0 rounded-[16px] border border-border bg-card px-6 py-7 shadow-[0_12px_40px_#2237270a]">
        <div className="mb-5 flex items-center gap-2.5">
          <Logo className="size-8" />
          <span className="text-xl font-bold tracking-[-0.7px]">Lieshees</span>
        </div>
        <h1 className="text-[22px] font-semibold tracking-[-0.6px]">
          Backend unavailable
        </h1>
        <p className="mt-1.5 text-sm leading-relaxed text-muted-foreground">
          The dashboard cannot reach the Lieshees backend from this origin.
        </p>
        <Alert variant="destructive" className="mt-4">
          <CircleAlert />
          <AlertTitle>Connection failed</AlertTitle>
          <AlertDescription>{message}</AlertDescription>
        </Alert>
        <p className="mt-4 text-xs leading-relaxed text-muted-foreground">
          Start the backend, or serve this exported dashboard from the
          backend&apos;s configured <code>static_dir</code> so requests stay
          same-origin.
        </p>
        <Button className="mt-5" onClick={onRetry}>
          <RefreshCw />
          Retry connection
        </Button>
      </Card>
    </div>
  );
}
