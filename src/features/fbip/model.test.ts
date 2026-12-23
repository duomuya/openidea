/**
 * The URL helpers are a port of the plugin's `ToolUtils`; the vectors are the ones
 * `ide_fbip::home::jdbc_url_helpers_match_the_plugin` asserts, so the dialog and the
 * backend cannot drift apart.
 */
import { describe, expect, it } from "vitest";
import { isJdbcUrl, jdbcInfo, jdbcUrl, odbcUrl, parseAutoFormat } from "./model";

describe("fbip model URL helpers", () => {
  it("classifies URLs like ToolUtils.isJDBCUrl", () => {
    expect(isJdbcUrl("jdbc:mysql://127.0.0.1:3306/biz")).toBe(true);
    expect(isJdbcUrl("jdbc:oracle:thin")).toBe(false);
  });

  it("reads host, port and database like ToolUtils.getJDBCInfo", () => {
    expect(jdbcInfo("jdbc:mysql://127.0.0.1:3306/fbip_v81_20250618")).toEqual({
      host: "127.0.0.1",
      port: "3306",
      database: "fbip_v81_20250618",
    });
    expect(jdbcInfo("no-marker-here")).toBeNull();
  });

  it("rebuilds URLs like ToolUtils.getJDBCUrl (backend jdbc_url vectors)", () => {
    expect(jdbcUrl("jdbc:mysql://127.0.0.1:3306/fbip_v81_20250618", "newdb", "192.168.1.9", "3307")).toBe(
      "jdbc:mysql://192.168.1.9:3307/newdb",
    );
    // An empty port keeps the template's port; the query string survives.
    expect(jdbcUrl("jdbc:mysql://h:3306/db?useSSL=false", "x", "h2", "")).toBe("jdbc:mysql://h2:3306/x?useSSL=false");
  });

  it("replaces the segment after the last colon like ToolUtils.getODBCUrl", () => {
    expect(odbcUrl("PostgreSQL", "newdb")).toBe("newdb");
    expect(odbcUrl("jdbc:odbc:dsn", "newdb")).toBe("jdbc:odbc:newdb");
  });

  it("parses the auto-format example user/password@host:port/db", () => {
    expect(parseAutoFormat("root/123456@192.168.1.5:3306/mydb")).toEqual({
      user: "root",
      password: "123456",
      host: "192.168.1.5",
      port: "3306",
      dbName: "mydb",
    });
    expect(parseAutoFormat("not an example")).toBeNull();
  });
});
