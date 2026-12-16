/**
 * Appearance & Behavior › System Settings › HTTP Proxy: how the IDE's own
 * connections (HTTP Client, tool / JDK / agent downloads, update checks) reach
 * the network. A manual proxy also reaches child processes as `HTTP_PROXY`.
 */
import { useId } from "react";
import { tx } from "@/platform/i18n";
import {
  PROXY_PORT_LIMITS,
  proxyProblem,
  withProxyKind,
  type ProxyKindValid,
  type ProxyModeValid,
  type ProxySettingsValid,
} from "@/platform/proxySettings";
import { Checkbox, Input, Radio, T } from "@/ui";
import { FormGroup, NumberInput, Row, SearchLabel } from "../components/Form";
import { usePageContext, useSetting } from "../components/context";
import { stage } from "../model/staging";
import type { PageSpec } from "./spec";
import styles from "./HttpProxy.module.css";

const MODES: Array<{ value: ProxyModeValid; label: string; hint?: string }> = [
  { value: "none", label: "No proxy" },
  {
    value: "auto",
    label: "Auto-detect proxy settings",
    hint: "Uses the system proxy: the HTTP_PROXY, HTTPS_PROXY and NO_PROXY environment variables.",
  },
  { value: "manual", label: "Manual proxy configuration" },
];

const KINDS: Array<{ value: ProxyKindValid; label: string }> = [
  { value: "http", label: "HTTP" },
  { value: "socks", label: "SOCKS" },
];

/** The staged proxy settings and a setter per field (each written as its own key). */
function useProxy(): [ProxySettingsValid, (patch: Partial<ProxySettingsValid>) => void] {
  const [proxy] = useSetting<ProxySettingsValid>("proxy", "global");
  const { pageId } = usePageContext();
  const update = (patch: Partial<ProxySettingsValid>) => {
    for (const [field, value] of Object.entries(patch)) stage(pageId, "global", `proxy.${field}`, value);
  };
  return [proxy, update];
}

function ProxyOptions() {
  const [proxy, update] = useProxy();
  const name = useId();
  const kindName = useId();
  const ids = {
    host: useId(),
    port: useId(),
    noProxy: useId(),
    login: useId(),
    password: useId(),
  };
  const manual = proxy.mode === "manual";
  const auth = manual && proxy.authenticate;
  const problem = proxyProblem(proxy);
  return (
    <div className={styles.page}>
      <div className={styles.modes} role="radiogroup" aria-label={tx("Proxy")}>
        {MODES.map((m) => (
          <div key={m.value}>
            <Radio
              className={styles.radioRow}
              name={name}
              checked={proxy.mode === m.value}
              onChange={() => update({ mode: m.value })}
              label={<SearchLabel text={m.label} />}
            />
            {m.hint && (
              <div className={styles.hint}>
                <T>{m.hint}</T>
              </div>
            )}
          </div>
        ))}
      </div>
      <div className={styles.manual}>
        <div className={styles.kinds} role="radiogroup" aria-label={tx("Proxy type")}>
          {KINDS.map((k) => (
            <Radio
              key={k.value}
              className={styles.radioRow}
              name={kindName}
              checked={proxy.kind === k.value}
              disabled={!manual}
              onChange={() => update(withProxyKind(proxy, k.value))}
              label={<SearchLabel text={k.label} />}
            />
          ))}
        </div>
        <FormGroup>
          <Row label="Host name" htmlFor={ids.host}>
            <Input
              id={ids.host}
              className={styles.field}
              disabled={!manual}
              value={proxy.host}
              onChange={(e) => update({ host: e.target.value })}
            />
          </Row>
          <Row label="Port number" htmlFor={ids.port}>
            <NumberInput
              id={ids.port}
              value={proxy.port}
              onChange={(port) => update({ port })}
              {...PROXY_PORT_LIMITS}
              integer
              disabled={!manual}
              aria-label="Port number"
            />
          </Row>
          <Row
            label="No proxy for"
            htmlFor={ids.noProxy}
            hint="Comma-separated host names; * matches any characters, e.g. *.example.com, 192.168.*"
          >
            <Input
              id={ids.noProxy}
              className={styles.field}
              disabled={!manual}
              value={proxy.noProxy}
              onChange={(e) => update({ noProxy: e.target.value })}
            />
          </Row>
        </FormGroup>
        <div className={styles.toggle}>
          <Checkbox
            checked={proxy.authenticate}
            disabled={!manual}
            onChange={(authenticate) => update({ authenticate })}
            label={<SearchLabel text="Proxy authentication" />}
          />
        </div>
        <FormGroup indented>
          <Row label="Login" htmlFor={ids.login}>
            <Input
              id={ids.login}
              className={styles.field}
              disabled={!auth}
              value={proxy.login}
              onChange={(e) => update({ login: e.target.value })}
            />
          </Row>
          <Row label="Password" htmlFor={ids.password}>
            <Input
              id={ids.password}
              type="password"
              className={styles.field}
              disabled={!auth}
              value={proxy.password}
              onChange={(e) => update({ password: e.target.value })}
            />
          </Row>
        </FormGroup>
      </div>
      {problem && (
        <div className={styles.error} role="alert">
          <T>{problem}</T>
        </div>
      )}
    </div>
  );
}

export const HTTP_PROXY_PAGE: PageSpec = {
  id: "general.httpProxy",
  title: "HTTP Proxy",
  order: 2,
  keywords: ["proxy", "network", "socks", "http_proxy", "no_proxy", "connection"],
  sections: [
    {
      options: [
        {
          kind: "custom",
          label: "Manual proxy configuration",
          keywords: [
            "No proxy",
            "Auto-detect proxy settings",
            "Host name",
            "Port number",
            "No proxy for",
            "Proxy authentication",
            "Login",
            "Password",
            "Check connection…",
          ],
          component: ProxyOptions,
        },
      ],
    },
  ],
};
