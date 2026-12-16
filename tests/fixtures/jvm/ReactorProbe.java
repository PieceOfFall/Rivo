package testprobe;

import com.ruoyi.system.mapper.SysUserMapper;
import com.ruoyi.system.service.ISysUserService;
import org.springframework.context.support.GenericApplicationContext;

public final class ReactorProbe {
    private static volatile String sink;

    private static void profile() {
        String key = String.join("", java.util.Collections.nCopies(96, "accountDisplayName"));
        long started = System.nanoTime();
        while (System.nanoTime() - started < 1_600_000_000L) {
            sink = com.ruoyi.common.utils.StringUtils.toUnderScoreCase(key);
        }
    }

    public static void main(String[] args) throws Exception {
        System.setProperty("logback.configurationFile", "probe-logging.xml");
        try (GenericApplicationContext context = new GenericApplicationContext()) {
            context.registerBean("service", String.class, () -> ISysUserService.class.getSimpleName());
            context.refresh();
            if (SysUserMapper.class.getResource("/mapper/system/SysUserMapper.xml") == null) {
                throw new IllegalStateException("Mapper XML not found");
            }
            if (args.length == 1 && "profile".equals(args[0])) profile();
            int counter = 8;
            System.out.println("RIVO-REACTOR " + context.getBean("service") + " " + counter);
        }
    }
}
