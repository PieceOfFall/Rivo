package lib;

import java.lang.annotation.Documented;
import java.lang.annotation.ElementType;
import java.lang.annotation.Retention;
import java.lang.annotation.RetentionPolicy;
import java.lang.annotation.Target;

@Documented
@Retention(RetentionPolicy.RUNTIME)
@Target({ElementType.TYPE, ElementType.METHOD, ElementType.PARAMETER,
        ElementType.CONSTRUCTOR, ElementType.FIELD})
public @interface Api {
    String value() default "";
    boolean enabled() default false;
    int level() default 0;
    String[] tags() default {};
    Class<?> type() default Object.class;
    RetentionPolicy policy() default RetentionPolicy.CLASS;
}
