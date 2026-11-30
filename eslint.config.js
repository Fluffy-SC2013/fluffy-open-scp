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
    // 注入到游戏 UI / WebView 的 ES5 脚本：由 include_str! 按字节嵌入并以
    // 「整个文件是一个 IIFE 表达式」的方式求值，旧引擎不支持省略 catch 绑定。
    // 改写源码会改变已部署脚本字节，因此只在 lint 侧放宽对应规则。
    files: ['crates/sc-ui/src/**/*.js', 'probes/ui/**/*.js'],
    rules: {
      '@typescript-eslint/no-unused-expressions': 'off',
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
    files: ['**/*.test.cjs'],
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
