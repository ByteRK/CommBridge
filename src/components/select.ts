/**
 * AppSelect 的选项模型。
 *
 * `value` 保留原始类型（string / number），这样数字字段可以直接用 v-model
 * 绑定，不需要在调用点再做类型转换。
 */
export interface SelectOption<T extends string | number = string> {
  value: T;
  label: string;
  disabled?: boolean;
}
