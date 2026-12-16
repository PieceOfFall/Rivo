package nulls;

import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;

/** Run only the string-parameter cases named by the inspection test. */
public final class NullInputRunner {
    private NullInputRunner() {}

    public static void main(String[] args) throws Exception {
        for (String name : args) {
            Class<?> test = Class.forName("nulls." + name);
            Method run = test.getDeclaredMethod("run", String.class);
            try {
                Object result = run.invoke(null, (Object) null);
                System.out.println(name + " returned " + result);
            } catch (InvocationTargetException failure) {
                Throwable cause = failure.getCause();
                if (!(cause instanceof AssertionError || cause instanceof IllegalArgumentException
                        || cause instanceof IllegalStateException || cause instanceof NullPointerException)) {
                    throw failure;
                }
                System.out.println(name + " threw " + cause.getClass().getSimpleName());
            }
        }
    }
}
