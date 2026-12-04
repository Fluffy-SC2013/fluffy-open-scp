import eslint from '@eslint/js'
import prettier from 'eslint-config-prettier'
import globals from 'globals'
import tseslint from 'typescript-eslint'
import vue from 'eslint-plugin-vue'

// 文件长度纪律(用户指令 2026-10-27):新增 .ts 单文件 ≤1000 行,语义连贯,
// 尽量纯函数。存量超限文件在此挂账(存量已冻结的 property-editor 目录除外),
// 重构迁移后逐个移除名单——名单只允许缩短,不允许加长。
const legacyOversizeFiles = [
  'src/locales/index.ts',
  'src/pages/packages/components/property-editor/refinedRender.ts',
  'src/pages/studio/components/asset/useWorkbenchAsset.ts',
  'src/api/tauri.ts',
  'src/stores/uiWorkbench.ts',
  'src/api/data-source.ts'
]

export default tseslint.config(
  {
    ignores: ['.claude/**', 'dist/**', 'target/**', 'node_modules/**', 'src-tauri/gen/**', 'tools/**', 'website/**', 'output/**', 'tmp/**']
  },
  eslint.configs.recommended,
  ...tseslint.configs.recommended,
  ...vue.configs['flat/recommended'],
  {
    files: ['**/*.{js,mjs,cjs,ts,vue}'],
    languageOptions: {
      globals: {
        ...globals.browser,
        ...globals.node
      }
    },
    rules: {
      'vue/multi-word-component-names': 'off',
      'vue/no-v-html': 'off',
      'vue/no-restricted-html-elements': ['error', { element: 'select', message: 'Use FDropdown (or the FSelect wrapper backed by FDropdown), never a native select.' }],
      'vue/require-default-prop': 'off',
      'vue/attributes-order': 'off',
      'vue/one-component-per-file': 'off'
    }
  },
  {
    files: ['**/*.ts'],
    ignores: legacyOversizeFiles,
    rules: {
      'max-lines': ['error', { max: 1000, skipBlankLines: false, skipComments: false }]
    }
  },
  {
    // 由 include_str! 按字节嵌入、宿主以「整个文件是一个函数表达式」求值后
    // 再调用的 ES5 脚本（注入游戏 UI / WebView）。文件本身就是一个未使用的
    // 表达式；改写源码会改变已嵌入的脚本字节，因此只在 lint 侧关闭该规则。
    files: [
      'crates/sc-ui/src/highlight_control.js',
      'crates/sc-ui/src/inspect_dom_point.js',
      'crates/sc-ui/src/inspect_ui_tree.js',
      'crates/sc-ui/src/updater_test_button.js',
      'probes/ui/updater_live_reload.js',
      'probes/ui/updater_resource_dialog.js',
      'probes/ui/updater_test_bootstrap.js'
    ],
    rules: {
      '@typescript-eslint/no-unused-expressions': 'off'
    }
  },
  {
    // inspect_ui_tree.js 面向不支持省略 catch 绑定的旧引擎，故意保留未使用的
    // catch 参数与空 catch 块（尽力探测，失败即跳过）。
    files: ['crates/sc-ui/src/inspect_ui_tree.js'],
    rules: {
      '@typescript-eslint/no-unused-vars': ['error', { caughtErrors: 'none' }],
      'no-empty': ['error', { allowEmptyCatch: true }]
    }
  },
  {
    // 共享面板运行库：src-tauri 以 include_str! 原样打包进游戏（GOLDEN 运行库哈希
    // 受冻结约束）。函数内同名 `var` 重复声明在 ES5 中无副作用，不为 lint 改写字节。
    files: ['src/pages/studio/components/asset/panel-editor/native/runtime.js'],
    rules: {
      'no-redeclare': 'off'
    }
  },
  {
    // node:test 编写的 CommonJS 探针测试。
    files: ['crates/sc-ui/tests/**/*.test.cjs'],
    rules: {
      '@typescript-eslint/no-require-imports': 'off'
    }
  },
  {
    files: ['**/*.vue'],
    languageOptions: {
      parserOptions: {
        parser: tseslint.parser
      }
    }
  },
  prettier
)
