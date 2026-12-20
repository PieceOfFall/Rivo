package types;
public class Checks {
 public static <T> Box<T> expect(T value){return null;}
 public static <T extends Special> SpecialBox<T> expect(T value){return null;}
 public static <T extends Comparable<? super T>> OrderedBox<T> expect(T value){return null;}
 public static <T extends Throwable> FailureBox<T> expect(T value){return null;}
 public static <T> Box<T> user(T value){return null;}
 public static <T extends Special> SpecialBox<T> user(T value){return null;}
 public static <T> Box<T> sdk(T value){return null;}
 public static <T extends Comparable<? super T>> OrderedBox<T> sdk(T value){return null;}
 public static <T> Box<T> fails(T value){return null;}
 public static <T extends Throwable> FailureBox<T> fails(T value){return null;}
}
