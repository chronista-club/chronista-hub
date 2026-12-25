/**
 * `apps/lobby-desktop/ui/src` から共有している TSX（ThemeMenu 等）も、Solid は hub-web の node_modules から解決する。
 * ロビー側に node_modules があると runtime が 2 つ入って reactivity が壊れ、Docker（ロビーの node_modules 無し）では解決自体が落ちるため。
 */
export function singleSolid(root) {
  return {
    name: "single-solid",
    setup(build) {
      build.onResolve({ filter: /^(?:solid-js|@solidjs\/web)(?:\/.*)?$/ }, async (args) => {
        if (args.pluginData?.singleSolid) return undefined;
        const r = await build.resolve(args.path, {
          kind: args.kind,
          importer: args.importer,
          resolveDir: root,
          pluginData: { singleSolid: true },
        });
        if (r.errors.length > 0) return { errors: r.errors };
        return { path: r.path, external: r.external, sideEffects: r.sideEffects, namespace: r.namespace };
      });
    },
  };
}
