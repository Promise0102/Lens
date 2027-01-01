package com.doraemon.windsend.sync

import org.junit.Test

class IslandTargetTest {
    @Test fun oneOrManyDevices() = IslandTargetChecks.automaticConnectionRequiresVisibleMainAndExactlyOnePeer()
    @Test fun newConnection() = IslandTargetChecks.transportChangesRequireFreshAuthentication()
    @Test fun localAddresses() = IslandTargetChecks.noPublicDnsLoopbackOrRelayTraffic()
    @Test fun cancelDuringRead() = DropStreamChecks.blockedReadCancelsSession()
}
