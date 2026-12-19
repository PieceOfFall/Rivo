package check;
public class Absent {
    static void onlyInSource(){
        Library.hit("absent");
        Library.hit(1);
        Library.missing();
    }
    static void other(){onlyInSource();}
}
